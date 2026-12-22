# Auditoria de design — phase-54-implementation-draft.md

Documento: Implementation Draft (1334 linhas, §§1–30), "Implementation in progress, 2026-10-05"; base declarada: spec **Revision 2**. Spec atual: rev 5. Plano forward: `docs/superpowers/plans/2026-10-05-phase54-full-increments.md` (ver `design-2026-10-05-phase54-full-increments.md`). Relatório: `docs/audit/phase-54.md`.

Papel: input/traceabilidade (spec §0: "not authority"). A tabela mapeia o apêndice A da spec e a evidência atual.

| Draft § | Slice | Destino na spec | Estado verificado | Observação |
|---|---|---|---|---|
| 1–3 | propósito, metas, não-metas | spec §1/§2 | adotada | metas 1–16; meta 15 (migração) → bloqueada 54-B2 |
| 4.1–4.2 | disponível; ponto de migração (literais produzem slice) | spec §3 54-B2 | verdadeira (check.rs:4770 "transitional behavior") | |
| 4.3 | "Current implementation state (2026-10-05)" | — | **STALE**: diz "Not started: the fixed-array value half …, backends, `AlignedPtr`" mas I2–I4 estão landed (spec banner; tests/arrays/fixed_array_*.tn; check.rs:2696) | corrigir ou marcar histórico |
| 5 | estratégia | spec §6 | adotada | |
| 6 (54.1) | valor const | P54.2.2/2.3 | landed (const_generic.rs) | |
| 7 (54.2) | parâmetro const | P54.2.2.1 | landed (ast `const_ty`, `res.const_params`) | |
| 8 (54.3) | substituição/identidade | P54.2.3.5 | landed | |
| 9 (54.4) | avaliação/validação | P54.2.3.2 | landed; PARTIAL (E5402 só negativos) | |
| 10 (54.5) | semântica de valor | P54.2.7 | landed | |
| 11 (54.6) | literais/construção | P54.2.6 | landed exceto `[v;N]` (MISSING) | draft §11 "Error cases" |
| 12 (54.7) | indexação/slicing | P54.2.8 | landed; const-index pós-substituição ausente | |
| 13 (54.8) | ownership/drop/partial moves | P54.2.7 | landed; E5408 (rev 5) não está no draft | |
| 14 (54.9) | GC/metadados | P54.2.7.6 | landed (fixed_array_gc.tn) | |
| 15 (54.10) | `AlignedPtr<T,N>` | P54.2.11 | landed (E5405 unit) | sem `.tn` |
| 16–17 (54.11/54.12) | backends C/LLVM | P54.2.9.3 | landed (fixed_array_abi/nested/field) | |
| 18 (54.13) | Phase 42 meta | P54.2.10 | landed (const_size_*, const_generic_when) | |
| 19 (54.14) | Phase 48 I3 | spec §6 I5 | landed (const_generic_extend/predicate) | |
| 20 (54.15) | Phase 50/S2 migração | spec §3 54-B1/B2 | **bloqueada** | `Array<T>` lib existe; migração não feita |
| 21 | checklist de pipeline | spec §6 entry rule | adotada (informativa) | |
| 22 | diagnósticos | spec §4 | adotada; draft cita E5401 emitido; spec rev 2 reservou | divergência draft×spec |
| 23 | matriz de testes (23.1–23.8) | spec §7 | PARTIAL: 23.8 compile-fail quase ausente em `.tn` (só E5408) | phase-54 G6 |
| 24 | regressão | spec §7 | UNVERIFIED | |
| 25 | gates A–J | spec §7 DoD | A–H cobertos por testes existentes; I via const_generic_*; J bloqueado | |
| 26 | incrementos 54.1–54.16 | spec §6 | adotada | |
| 27 | primeiro slice vertical | spec §6 | landed | |
| 28 | riscos | spec §8 | adotada | |
| 29–30 | DoD, posição pós-54 | spec §7/§11 | adotada | |

## Conflitos

1. Draft §4.3 e banner "Basis ... Revision 2" ficaram para trás da spec rev 5; o draft não traz E5408, `--partial-moves`, nem a retirada do split stack/heap (rev 4).
2. Draft §22 vs spec §4: E5401 (reservado, não emitido).
3. Draft §11 prevê repetição `[v;N]` (P54-04); não implementada.
