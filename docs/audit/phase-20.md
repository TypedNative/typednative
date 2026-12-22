# Auditoria — Phase 20 `managed` + Strict Memory

## 0. Cabeçalho
- spec: `docs/plans/phase-20-managed-strict-memory.md`, Revision 1 (frozen). Banner: "Done — explicit `managed` in both modes; implicit fallback → P1900 note by default, E2001 + remediation under `--strict-memory`."
- designs: `docs/DESIGN.md` (§16, strict-memory), `design-adjust` → `design-design-adjust-g4.md`.
- código: `crates/parser/src/item.rs:parse_intents` (l.1439), `crates/analyses/src/mir_storage.rs:analyze`, `crates/analyses/src/report.rs:emit_storage_policy`, `crates/driver/src/cli.rs:259` (`--strict-memory`), `crates/driver/src/pipeline.rs:1016-1025`, `crates/driver/src/test_runner.rs:78-155`.
- testes: `tests/storage/{managed_explicit,strict_ok,strict_closure,strict_class_handle,strict_interface_value}.tn`, `tests/parser/surface_examples.tn:115` (managed read), unit `parses_managed_binding` (parser/lib.rs:671) e 9 em `mir_storage.rs`.

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P20.3.u1 | `StorageIntent=Managed` | §3 | OK | `ast::StorageIntent::Managed`; `parse_intents` item.rs:1445 | |
| P20.3.u2 | `CompileMode`/`StoragePolicy{allow_implicit_traced,allow_implicit_copy}` | §3 | DEVIATES | só `bool strict_memory` (`cli.rs:52`); sem `StoragePolicy` | `allow_implicit_copy` sem objeto (copy deferido) |
| P20.4.u1 | `resolve_managed(body,intent)->decision` | §4 | DEVIATES | ramo `explicit` em `mir_storage::analyze` l.87 | |
| P20.4.u2 | `enforce_strict(promotions,policy)` | §4 | DEVIATES | `report::emit_storage_policy(entries, strict_memory, handler)` | |
| P20.4.p1 | `managed` é sempre Heap+Traced "ou erro se tipo não gerenciável" | §4 pós | PARTIAL | `explicit → (Heap, Traced)` para qualquer tipo, inclusive `i32` (nenhuma checagem de "tipo não pode ser managed"; `rg` sem diagnóstico) | forma-fonte `let managed n = 1` aceita sem efeito |
| P20.4.p2 | Estrito: nenhuma promoção/cópia implícita | §4 pós | PARTIAL | só os gatilhos de `fallback=true` (closure escapante, handle owner) viram E2001 | ver §6 |
| P20.4.p3 | Remediação para todo erro estrito | §4 pós,§6.5 | OK | nota anexa em `report.rs:42-46` | texto genérico, uma só opção listada na mesma frase; sem teste de snapshot |
| P20.5.1 | `managed` decisão `{Heap,Traced}` reason ManagedRequested | §5.1 | OK | `mir_storage.rs:87-93`; unit `explicit_managed_is_not_a_fallback`, `explicit_managed_class_handle_is_not_a_fallback` | `reason` é string, sem enum |
| P20.5.1b | `managed` não muda ownership/acesso | §5.1,§6.3 | UNTESTED | `local.access` copiado para entry; codegen **ignora** `LocalDecl.storage` (`rg` só em `mir_access.rs`/`mir/lower.rs`) | `managed` é um rótulo que não aloca diferente |
| P20.5.2a | Ordem canônica `managed` antes de `access` | §5.2 | OK | `parse_intents`; `tests/parser/surface_examples.tn:116` | |
| P20.5.2b | `let read managed x` normalizado com Note (N2002) | §5.2,§7 | MISSING | `parse_intents` aceita qualquer ordem em silêncio (loop sem ordem) e **não emite N2002** | forma aceita sem diagnóstico (spec diz Note durante transição) |
| P20.5.2c | `managed` repetido / `read write` repetidos | §5.2 | OK | um slot de acesso: `managed managed` → `break` + erro de parse genérico; `read write x`, `read move x`, `managed read write` → **E0002** via `set_access` (antes o último vencia em silêncio) | `tests/storage/access_modifier_conflict.tn`; unit parser `two_access_modifiers_are_e0002` |
| P20.5.3 | Estrito: promoção implícita → E2001 + remediação | §5.3 | PARTIAL | ver P20.4.p2; texto E2001: "`x` requires managed storage" + nota "implicit GC fallback is disabled; ..." (report.rs:40-45) | divergência de texto vs §5.3 (frase em 2 parágrafos); o diagnóstico **não tem span** (sem `with_primary`) |
| P20.5.3b | O modo strict e declarado pelo pacote (S25, rev 5) | §9 item 2 | OK | `pkg/src/manifest.rs` (`semantics.strict_memory`), `driver/src/pipeline.rs` (`strict_memory_for` por `SourceId`; a flag CLI so liga) | `driver/tests/packages.rs::strict_memory_is_a_package_declaration` | |
| P20.5.4 | `managed` explícito permitido em ambos modos | §5.4,§6.4 | OK | `tests/storage/managed_explicit.tn` (`--strict-memory`) | |
| P20.5.5a | Matriz: managed explícito allowed/allowed | §5.5 | OK | idem | |
| P20.5.5b | Traced por unprovable → nota/E2001 | §5.5 | PARTIAL | closure/handle apenas | |
| P20.5.5c | Copy managed→local → nota/E2001 | §5.5 | DEFERRED | Phase 19 | linha da matriz não aplicável |
| P20.5.5d | Promote managed→local → nota/E2001 | §5.5 | DEFERRED | Phase 19 | |
| P20.5.5e | Stack/owned determinístico permitido | §5.5 | OK | `strict_ok.tn` + `.expected` `5` | |
| P20.6.1 | Estrito nunca aloca managed silenciosamente | §6.1 | DEVIATES | alocações GC fora de `fallback`: strings (`tn_alloc_checked_desc`), `Format`, `Array<T>`/`tn_default_alloc`, closures não escapantes... `StorageEntry` não vê strings/slices (`fallback=false` p/ `Owned`) | `--strict-memory` aceita programas que usam GC runtime (string template aloca no coletor) — decidir se strings estão fora do escopo |
| P20.6.2 | Mesmo programa compila em default e erra em estrito | §6.2 | OK | `strict_closure.tn` vs `fallback_explained.tn` (default) | |
| P20.6.3 | `managed` afeta só storage, `Managed<T>` rejeitado | §6.3,§10 | MISSING | nenhum teste "Managed<T> rejected" (`rg 'Managed<'` vazio) | `Managed` provavelmente é identificador desconhecido (erro genérico de resolve); sem teste dedicado |
| P20.7.E2001 | E2001 | §7 | OK | emitido `report.rs:39`; 3 testes `strict_*` | `//~ ERROR E2001` só confere código |
| P20.7.N2002 | N2002 | §7 | MISSING | nunca emitido | |
| P20.7.N2003 | N2003 (managed explícito selecionado) | §7 | MISSING | nunca emitido; `reason` só aparece em `--explain-memory` | |
| P20.8.1 | run-pass `let managed state = State()` em ambos modos | §8 | OK | `managed_explicit.tn` (strict); default em `surface_examples.tn:115` | |
| P20.8.2 | traced fallback compila + nota (default) | §8 | PARTIAL | compila (`fallback_explained.tn`), nota P1900 não afirmada | |
| P20.8.3 | mesmo fallback falha E2001 em estrito | §8 | OK | `strict_closure.tn` | |
| P20.8.4 | snapshot E2001+remediação | §8 | MISSING | — | |
| P20.8.5 | unit policy matrix | §8 | PARTIAL | unit de `mir_storage` cobrem `fallback` flag, não `emit_storage_policy` | |
| P20.9.4 | matriz implementada e testada | §9 | PARTIAL | linhas 3/4 deferidas | |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E2001 | §7 | `analyses/src/report.rs:emit_storage_policy` | `tests/storage/strict_closure.tn`, `strict_class_handle.tn`, `strict_interface_value.tn` | OK (sem span; sem snapshot) |
| N2002 | §7 | nunca | — | MISSING |
| N2003 | §7 | nunca | — | MISSING |
| P1900 | (Phase 19) | idem | nenhum | UNTESTED |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| explicit `managed` em ambos modos | VERDADEIRA (só rótulo) | `managed_explicit.tn`; sem efeito em codegen |
| fallback → P1900 por padrão | VERDADEIRA, sem teste | report.rs:48 |
| E2001 + remediação sob `--strict-memory` | VERDADEIRA | report.rs:36-46 |
| Omite: N2002/N2003 e normalização de ordem não existem | LACUNA | rg |

## 4. Design ↔ spec
- Spec §5.2 diz que o parser aceita `let read managed x` e o analisador normaliza com Note; o parser aceita (qualquer ordem), mas **ninguém emite a Note** → silencioso.
- §10 "`managed` mistaken for a type": sem teste.
- §4 pós "ou erro se o tipo não puder ser managed" sem definição de tipos não-gerenciáveis (ex.: `Ptr<T>`, tipos `Copy` escalares) — spec-gap.
- Interação `strict` + `trusted`/FFI/`Array<T>` (alocação GC em stdlib) não definida; a Phase 50 usa `tn_default_alloc` (GC) sob `--strict-memory` sem diagnóstico.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `StoragePolicy` não existe |
| algoritmo | 1 | o que conta como "promoção implícita" não é enumerado |
| exemplo trabalhado | 1 | só texto E2001 |
| tabela de erros | 1 | N2002/N2003 sem gatilho exato |
| interfaces | 1 | funções §4 inexistentes |
| critérios de aceite | 1 | "implemented and tested" para linhas deferidas |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `--strict-memory` não cobre GC implícito além de closure/handle (strings/Format, `tn_default_alloc`, slices) → promessa "nunca aloca managed silenciosamente" falsa | spec-defect/impl-defect | P20.6.1 | alta | spec 20 + analyses |
| `managed` aceita qualquer tipo (`let managed n = 1`) sem erro/nota e não tem efeito de codegen. Corrigido 2026-10-19/20: N2003 e a decisão de storage (`--explain-memory`); para um escalar a v1 **não** muda o armazenamento físico de propósito (diferença não observável; rev 3) | impl-defect | P20.4.p1, P20.5.1b | média | analyses |
| `let read managed x` aceito sem N2002; `read write x` aceito silenciosamente. Corrigido 2026-10-19/20: a ordem não canônica emite **N2002**; dois modificadores de acesso são inválidos (um slot) e o parser reporta **E0002** | impl-defect | P20.5.2b/c | média | parser |
| E2001 sem span primário (usuário não sabe a localização) | impl-defect | P20.5.3 | média | analyses report |
| N2003/N2002 declarados e nunca emitidos | spec-defect | P20.7 | baixa | spec |
| Sem teste de `Managed<T>` rejeitado nem P1900/E2001 snapshot | test-missing | P20.6.3, P20.8.4 | baixa | tests |

## 7. Dados de conversão v2
- `docs/status/phase-20.md`: banner l.8; §12 permanece.
- Mapa: parser `parse_intents` → HIR param/local `storage` → `mir::LocalDecl.storage` (`mir/lower.rs:357,448`) → `mir_storage::analyze` → `report::emit_storage_policy` ← flag `strict_memory` (cli.rs:259, pipeline.rs:1025, test_runner.rs:92).
- Falta criar: `StoragePolicy`, N2002/N2003, span em E2001, enumeração das fontes de GC implícito sob estrito.
- Exemplo: `tests/storage/strict_closure.tn` → `StorageEntry{fallback:true}` → `E2001`.
- Incógnita: se `string`/`Format` contam como "implicit GC fallback" (decisão de design).
