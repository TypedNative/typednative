# Auditoria — Phase 19 Automatic GC Fallback

## 0. Cabeçalho
- spec: `docs/plans/phase-19-automatic-gc-fallback.md`, Revision 1 (frozen). Banner: "Done (with recorded deferrals) — implicit `Heap + Traced` fallback with P1900 explanation and strict-mode E2001 conversion landed; managed→local promote/copy/reject (E1901/N1902) deferred."
- designs: `docs/DESIGN.md` (§16 GC fallback explicado, §19 managed→local — citados pela spec), `design-adjust` → `design-design-adjust-g4.md`.
- código: `crates/analyses/src/mir_storage.rs` (`analyze`, `StorageEntry.fallback`), `crates/analyses/src/report.rs` (`emit_storage_policy`, `explain_storage`), `crates/analyses/src/mir_storage_boundary.rs` (`check_boundary`, E1501), `crates/driver/src/pipeline.rs:1016-1025`.
- testes: `tests/storage/{fallback_explained,strict_closure,strict_class_handle,strict_interface_value,managed_explicit,e1501_*}.tn`; unit em `mir_storage.rs` (9) e `mir_storage_boundary.rs`.

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P19.3.u1 | `Promotion{local,from,to,reason,explanation}` | §3 | MISSING | não existe tipo; só `StorageEntry{…, reason: String, fallback: bool}` (`mir_storage.rs:32`) | sem `from`/`to`/`explanation` separada |
| P19.3.u2 | `BoundaryAction = Promote|CopyValue|Reject` | §3 | MISSING | `rg` sem resultado; só Reject como E1501 | DEFERRED no banner |
| P19.4.u1 | `resolve_fallback(body,decisions)->{rewrites,promotions,errors}` | §4 | DEVIATES | `mir_storage::analyze` + `report::emit_storage_policy`; **sem rewrites** (nada consome `StorageEntry` em codegen: `rg StorageEntry` só em analyses/driver) | a decisão é só rótulo diagnóstico |
| P19.4.p1 | Todo valor não resolvido é classificado ou promovido com explicação | §4 pós | PARTIAL | só 2 gatilhos geram `fallback=true`: handle owner (`requires_traced_storage`) e closure escapante (`mir_storage.rs:94,109`); qualquer outro escapante vira `Heap + Owned` "single owner" (l.116) | não existe classe `Unprovable` |
| P19.4.p2 | Boundary managed→local resolvido (promote/copy/reject) | §4 pós | PARTIAL | só reject certo: `check_boundary` (E1501), de frame-slice → traced | promote/copy DEFERRED |
| P19.4.p3 | Cada promoção produz exatamente um PERFORMANCE NOTE | §4 pós,§6.1 | PARTIAL | `emit_storage_policy` emite P1900 por entrada `fallback` (report.rs:48); sem dedupe por binding; sem teste | |
| P19.5.1 | Unprovable → `Heap+Traced` com `RequiresTracing` | §5.1 | PARTIAL | idem P19.4.p1; sem enum `StorageReason` | |
| P19.5.2 | Texto explicativo "`state` escapes through returned closure `handler`... selected storage: Heap + Traced" | §5.2 | DEVIATES | texto real: "`x` requires managed storage; selected storage: Heap + Traced (escaping closure requires managed storage)" (report.rs:50) | não nomeia o closure/escape de Phase 14; formato diferente do §16 |
| P19.5.3a | Promote(B) | §5.3,§5.5 | DEFERRED | — | banner |
| P19.5.3b | CopyValue(B) | §5.3 | DEFERRED | — | |
| P19.5.3c | Reject(B) = E1901 | §5.3,§7 | DEVIATES | emitido como **E1501** (`mir_storage_boundary.rs:render_e1501`), código da Phase 15 | `E1901` nunca emitido |
| P19.5.4 | Modo estrito converte em erro | §5.4 | OK | `emit_storage_policy(strict=true)` → E2001; `tests/storage/strict_closure.tn`, `strict_class_handle.tn`, `strict_interface_value.tn` | |
| P19.5.5 | Aplicar rewrites (Alloc/Drop/roots ajustados) | §5.5 | MISSING | não há rewriting; ver P19.4.u1 | |
| P19.6.1 | Sem fallback silencioso: toda promoção traced tem nota | §6.1 | PARTIAL | cada `fallback` tem P1900/E2001; mas handles `read`/`write` de objetos traced e campos de struct com handle **não** geram nota (borrowed "keep frame-bounded") | e `managed` explícito não gera N2003 |
| P19.6.2 | Fallback nunca resolve conflito de acesso | §6.2 | UNTESTED | `mir_access` não consulta `StorageEntry` (rg) | sem teste "invariant" |
| P19.6.3 | Objetos gerenciados não retêm refs inválidas | §6.3 | PARTIAL | E1501 só slice-frame certo (comentário l.1-40 lista exclusões: closures, aninhado, `address_of`, `Ptr<T>`) | formas aceitas **sem diagnóstico** |
| P19.6.4 | Decisões determinísticas | §6.4 | UNVERIFIED | iteração `HashMap` em `analyze` (escapes), saída ordenada por `body.locals` | ok na prática |
| P19.7.P1900 | P1900 PerfNote | §7 | OK | `report.rs:48`; `tests/storage/class_handle_p1900.tn` (`//~ NOTE P1900 <texto>`) e `crates/driver/tests/ui.rs` | cobertura verificada em 2026-11-01 |
| P19.7.E1901 | E1901 | §7 | MISSING | — | DEFERRED |
| P19.7.N1902 | N1902 | §7 | MISSING | — | DEFERRED |
| P19.8.1 | run-pass: valor que exige managed emite PerfNote | §8 | MISSING | `fallback_explained.tn` testa `--explain-memory`, não a nota | |
| P19.8.2/3 | promote/copy no boundary | §8 | DEFERRED | — | |
| P19.8.4 | compile-fail E1901 | §8 | DEVIATES | só E1501 (`tests/storage/e1501_*.tn`) | |
| P19.8.5 | snapshot do texto da nota | §8,§9.3 | OK | o marcador de `class_handle_p1900.tn` prende tambem o texto (`requires managed storage; selected storage: Heap + Traced`), entao uma nota reescrita falha | cobertura verificada em 2026-11-01 |
| P19.8.6 | invariante conflitos de acesso | §8 | MISSING | — | |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| P1900 | §7 | `report.rs:emit_storage_policy` | nenhum | UNTESTED |
| E1901 | §7 | nunca | nenhum | MISSING/DEFERRED |
| N1902 | §7 | nunca | nenhum | MISSING/DEFERRED |
| E2001 (Phase 20) | referenciado §5.4 | `report.rs:39` | `tests/storage/strict_*.tn` | OK |
| E1501 (órfão desta spec; Phase 15) | ausente | `mir_storage_boundary.rs` | `tests/storage/e1501_*.tn` (6) | órfão aqui |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| implicit Heap+Traced fallback com explicação P1900 | VERDADEIRA mas limitada | só closure escapante + handle owner; sem snapshot |
| strict-mode E2001 landed | VERDADEIRA | testes `strict_*` |
| promote/copy/reject (E1901/N1902) deferred | VERDADEIRA | rg |
| Omitido: não há `Unprovable`; decisões não alimentam codegen | LACUNA | `rg StorageEntry` |

## 4. Design ↔ spec
- Spec §5.2 exige explicação "nomeia o valor e a razão de escape (Phase 14)"; a razão em `StorageEntry.reason` é string fixa por ramo, não o `EscapeKind`.
- Spec §5.1 pressupõe classe `Unprovable` da Phase 15; Phase 15 (§ fora do grupo) não a produz (verificado: `analyze` não tem esse ramo).
- Decisão de Phase 27 rev 5 (class handle owner → traced fallback) é acrescentada em `mir_storage.rs:68-86` com comentário `SPEC-GAP`; não está em Phase 19 §5.1.
- §12 "per-binding suppression" aberta; sem código assumindo.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `StorageReason` indefinido |
| algoritmo | 1 | critério de "B can be promoted"/"identity observable" ausente |
| exemplo trabalhado | 1 | só texto da nota (§5.2) |
| tabela de erros | 1 | E1901 vs E1501 não reconciliados |
| interfaces | 1 | `resolve_fallback` inexistente |
| critérios de aceite | 1 | "snapshot-tested" sem arquivo |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| P1900/E2001 só cobrem closure escapante e handles-dono; outras fontes de gerenciamento (alloc de `class` via `read`/`write`, buffers GC em `tn_default_alloc`, `Array<T>` etc.) não geram nota nem E2001 sob `--strict-memory` → "strict" aceita alocação GC silenciosa | impl-defect | P19.6.1 / P20.6.1 | alta | analyses mir_storage |
| E1501 exclui closures/aninhados/`Ptr<T>`/`address_of`; esses fluxos managed→local são aceitos sem diagnóstico | impl-defect | P19.6.3 | média | analyses mir_storage_boundary |
| Sem teste de P1900 nem snapshot do formato | test-missing | P19.7.P1900, P19.8.5 | média | tests/storage |
| `StorageEntry` não alimenta codegen: "promoção" é só rótulo; spec §5.5 supõe rewriting | spec-defect | P19.5.5 | média | spec 19 |
| E1901 declarado ≠ E1501 emitido | spec-defect | P19.5.3c | baixa | docs |

## 7. Dados de conversão v2
- Status para `docs/status/phase-19.md`: linha 8 do banner; §12 (decisões abertas) ficam na spec.
- Mapa: decisão `mir_storage::analyze` → `report::emit_storage_policy` (driver `pipeline.rs:1016-1025`); boundary `mir_storage_boundary::check_boundary`.
- Falta criar: tipo `Promotion`/`StorageReason` (ou ajustar spec ao rótulo); texto de nota com `EscapeKind`; testes snapshot P1900.
- Exemplo: `tests/storage/strict_closure.tn` (default: P1900; strict: E2001).
- Incógnita: se Promote/Copy têm algum efeito observável dado que codegen ignora `StorageEntry` (talvez remover da spec).
