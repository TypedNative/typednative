# Auditoria de design — `docs/design/design-adjust.md` (v0.2.1) — parte do grupo G3 (fases 09–15)

Escopo: apenas seções relacionadas a ownership/move, liveness, access, loops de acesso, escape e storage. Seções de outros grupos estão listadas ao final como "não auditadas aqui". Observação geral: **as referências numéricas "design §N" das specs 09-15 não batem com a numeração atual deste arquivo** (ex.: phase-15 cita "design §39" para `--explain-memory`, mas §39 aqui é "Iterator protocol"; phase-13 cita "§53" correto; phase-12 cita "§12" correto). Registrar como defeito de referência cruzada.

## 1. Seções e decisões com destino

| Seção | Decisão do design | Destino | Observações / conflito |
|---|---|---|---|
| §7 Access (modos `read/write/move`) | três modos; não determinam ABI | adotada → P11.3.1, P11.5.6, P09.5.2b | `AccessDecl` em `body.access`; `HirAccess::{Owned,Read,Write,Move}` |
| §7.1 `read` | observa, não modifica, não possui; readers coexistem | adotada → P11.5.3a, P12.5.2a | **parcial**: mutação via `IndexSet`/atribuição inteira ao dono não verificada (P11.5.3b) |
| §7.2 `write` | exclusividade lógica; GC não valida conflito | adotada → P12.5.2b; "GC não remedeia" → P12.5.6 | sem teste de independência de GC |
| §7.3 `move` | transfere ownership; uso posterior é erro | adotada → P09.5.2b (E0801) | `move_twice.tn`, `use_after_move.tn` |
| §8 Whole-local move no MVP; partial move fora | adotada → P09.3.4; **superada** por Phase 28 (`--partial-moves`, `Projection::{Field,Payload,Index}`) | spec 09 não registra a flag; §53 "Partial move compile-fail no MVP" vale só sem a flag |
| §9 ABI/Representation fora de Access | adotada → P11.5.6, P11.6.6 | inspeção apenas |
| §10 Bindings `read/write/move` | adotada | testes `tests/access`, `tests/move` |
| §11 NLL (read termina no último uso) | adotada → P11.5.1 | implementada via `last_use` + intervalo; **bug** `last_use` com uso no terminador (P10.5.3b); "data-flow inicial é suficiente" cumprido |
| §11 "`read/write` só entram após CFG + liveness + last-use" | adotada (ordem de fases) | CFG = o próprio MIR (ver phase-05..08) |
| §12 Read+Read válido | adotada → P12.5.2a | `tests/access/read_read.tn` |
| §12 Read+Write sem sobreposição válido (NLL) | adotada → P11.8.1 | `nll_read_then_write.tn` (check-only) |
| §12 Read+Write com sobreposição inválido | adotada → P12.5.2b | `read_write_conflict.tn` (E1101) |
| §12 Move + acesso ativo inválido | adotada → P11.5.3c / P12.5.4 (E1103) | `move_during_read.tn`; vale também para raw/MemCopy? não (P11.5.3d) |
| §13 Alias L1 (binding identity, fields, ownership direto) | adotada → P12.5.3 | L2/L3 em Phase 23 (`alias.rs`, grupos de handle G08) — superando "different bindings are distinct" |
| §13 "Rejeitar conservadoramente o não provável" | **parcialmente adotada** → P12.5.5 (índice dinâmico) MISSING; acessos de elemento não registrados | acesso por índice aceito sem diagnóstico (UNVERIFIED) |
| §14 Storage: location `stack|heap|static`; lifetime `local|owned|region|traced` | parcialmente adotada → P15.3.1 | `Static` e `Region` ausentes no código; combinação `Static + Static` sem implementação |
| §19 Managed → Local: promover / copiar / rejeitar | adotada só "rejeitar" → P15.5.3 (E1501, só witnesses certos) | promoção/cópia: Phase 19 (`DEFERRED` na spec 15) |
| §20 Storage Analysis consome Liveness, Ownership, Access, Escape, Alias | **não adotada** na implementação: `mir_storage::analyze(mir, escape, check)` só usa escape | P15.4.1 |
| §20 responsabilidades "promoções, explicações" | parcialmente → P15.5.5 | razões sem mecanismo (P14.5.5) |
| §33 `for...of` padrão `read`, não consome | adotada → P13.4.2, P13.5.2a | `for_of_non_consuming.tn` check-only |
| §34 `for write ... of`: coleção mutável, sem aliases, elemento `write` | **parcialmente adotada** → P13.5.2b MISSING (sem E1301) | aceita `for write` sobre coleção `read`/`Range` (UNVERIFIED) |
| §35 `for move ... of` deferido | adotada → P13.5.6 (E0010) | `deferred_for_move.tn` |
| §36 `for...in` índices | adotada → P13.5.2d | `collections/for_in.tn` |
| §37 `for...in` não é reflection (struct = erro) | adotada com **código diferente** → P13.5.5 (E2401, não E1303) | |
| §38 coleções iteráveis: Array/Slice/Range (of), Array/Slice (in) | **superada** por Phase 24 (protocolo custom) | spec 13 não atualizada |
| §39 Iterator protocol não entra no MVP | **superada** por Phase 24 | |
| §44 MIR com `StorageLive`, `ReadAccess/WriteAccess`, `EndAccess`, `Drop`, `StorageDead` | **não adotada** (MIR real não produz esses nós) | afeta P09.5.2g-h, P10.4.2, P11.4.2; o design §44 é ilustração, mas specs 09-11 o tomam por normativo |
| §45 MIR e loops (`Len`, `ReadElement`, CFG) | adotada → P13.3.2 | `hir/lower.rs` lower_for |
| §47 MIR verifier deve validar use-after-move, double drop, dangling access, r/w conflicts, move durante acesso, managed/local, drop obligation, merge de ownership, payload | **parcialmente**: validações vivem nas análises (`mir_ownership`, `mir_access`, `mir_drops::verify`, `mir_storage_boundary`); `mir::verify` só estrutural (E0601/E0605/E0606/E0607) | dono da checagem estrutural: outro grupo (phase-06/07) |
| §52 Fases 9-15 (roteiro) | adotada | divergências registradas em phase-09..15 (banners de `EndAccess`/StorageLive stale) |
| §52 Fase 14 "aggregates" no escape | **não adotada** → P14.5.1g (construtores de agregado não propagam) | |
| §53 Testes fundamentais (for-of, for write, for-in, struct for-in, partial move) | adotada → `tests/access/for_*.tn`, `tests/move/partial_*` (sob flag) | `for write` exige "acesso mutável válido": sem teste negativo (E1301) |
| §54 Invariantes 1, 4, 6, 9, 10 | 1: adotada (P13.4.2); 4 (`for write` exige write real): **não adotada** (P13.5.2b); 6: adotada (E2401); 9 ("patterns não escondem partial move"): adotada → E2509/E2508 (`pattern_move_*`, Phase 28/46); 10: inspeção | |
| §55 Questões abertas: partial move semantics, consuming iterator | **superada/fechada** por Phase 28 (partial move), Phase 24 (iterator) | |

## 2. Conflitos design ↔ spec ↔ código

| # | Conflito | Fontes | Tratamento |
|---|---|---|---|
| C1 | Design §8/§53 "partial move compile-fail no MVP" vs. `--partial-moves` (Phase 28) | design §8; `mir_ownership.rs:1-11`; `tests/move/partial_field_*.tn` | spec 09 (frozen rev 3) mantém "projections not allowed"; aplicar precedência plans > design e **registrar** a flag na spec 09 |
| C2 | Design §44 usa nós `ReadAccess/EndAccess/StorageLive`; MIR real não | design §44; `mir/data.rs:833-849` | decidir: produzir os nós ou remover da spec/design (design-open) |
| C3 | Design §34 e §54.4 exigem acesso mutável real; código aceita | `hir/lower.rs:2308-2320` | impl-defect (P13.5.2b) |
| C4 | Design §37/§53 não fixa código de erro; spec 13 usa E1303, código usa E2401 | `ty/check.rs:5227` | spec-defect; alinhar ao código |
| C5 | Design §20 lista Liveness/Access/Alias como insumos de Storage; código só usa escape | `mir_storage.rs:50` | plan-defect |
| C6 | Referências "design §N" nas specs com numeração obsoleta | specs 12-15 | corrigir referências na reestruturação v2 |
| C7 | Códigos de diagnóstico: spec 11 usa E1101 para mutação em read (§5.3) e E1001 (§7) | `phase-11` §5.3 vs §7 | spec interna; código segue §7 |
| C8 | E0801/E0803 usados pela ownership e também pelo backend LLVM (E0801) / link (E0803) | `mir_ownership.rs:218`, `codegen-llvm/body.rs`, `driver/pipeline.rs:1370` | colisão de espaço de códigos (já em phase-08) |

## 3. Decisões abertas no design relevantes ao grupo
- "Alias L2/L3" (§13): em andamento em Phase 23 (`alias.rs`); não fechada em §55.
- "Promoção/cópia managed→local" (§19): aberta (Phase 19); hoje só rejeita com witnesses certos (aceita silenciosamente o resto: `mir_storage_boundary.rs` cabeçalho).
- Representação de acesso (§9): fechada por inspeção (sem ponteiro em `Access`).

## 4. Seções não auditadas neste relatório (outros grupos)
§1-6, §15-18 (managed, GC, roots), §21-22 (errors/panic), §23-32, §40-43 (`if let`, `while let`, `while/loop`, methods, generics), §46 (MIR `while let`), §48-51 (backends, pipeline), §52 (fases 1-8 e 16-26), §56-58.
