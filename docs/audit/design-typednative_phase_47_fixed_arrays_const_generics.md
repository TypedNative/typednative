# Auditoria de design — typednative_phase_47_fixed_arrays_const_generics.md

ATENÇÃO: "phase_47" no nome = **Phase 54 Fixed Arrays + Const Generics** (não a fase 47 async). Design: "Adopted Specification draft — Revision 3" (2571 linhas, §§1–68 + Revision 2 additions + Revision 3 ledger G14). Spec: `docs/plans/phase-54-fixed-arrays-const-generics.md` rev 5. Relatório da fase: `docs/audit/phase-54.md`.

Observação estrutural: o design está em **Revision 3**; a spec evoluiu para rev 5 (rev 4: `[T;N]` = açúcar; rev 5: E5408). O corpo do design (§6) e o ledger rev 3 ainda descrevem a mesma decisão P54-10 como "[T; N] retained spelling, `Array<T,N>` canonical" — coerente com a spec rev 4, mas **o design não registra E5408 nem a regra rev 5 de element-move**.

| Design § | Tema | Destino | Observação |
|---|---|---|---|
| 1–2 | propósito, princípios | adotada→spec §1 | |
| 3 | taxonomia de coleções | adotada→P54.2.1.* | |
| 4 | arrays dinâmicos | aberta/bloqueada (P54-11, 54-B2) | `Array<T>` existe como lib (`resolve/stdlib.rs:ALLOC_ARRAY`) |
| 5 | arrays fixos | adotada→P54.2.1.1 | |
| 6 | sem `[T; N]` obrigatório; `Array<T,N>` canônico | adotada→P54.2.1.2 (**DEVIATES**: código só aceita `[T;N]`) | conflito de grafia: ledger C2 retém `[T;N]`; implementação nunca implementou `Array<T,N>` |
| 7 | distinção interna `DynamicArray`/`FixedArray` | adotada→P54.2.1.5 | |
| 8–9 | slices; fixed×slices | adotada parcial→P54.2.8.3; representação aberta (P54-09) | |
| 10–11 | vec/mat | adotada→P54.2.1.4, P54.2.12.1 | Phase 30 dona |
| 12–13 | parâmetros e valores const generic | adotada→P54.2.2.1-2.3 | domínio: aceita const tipado ≠ usize (phase-54 G5) |
| 14 | tipo do comprimento | adotada→P54.2.2.4 | |
| 15 | zero-length | adotada→P54.2.2.5 | |
| 16–18 | identidade, monomorphization, compilation-instance identity | adotada→P54.2.3.5 | HOST/TARGET (C7) UNVERIFIED |
| 19–20 | args const e expressões em tipos | adotada→P54.2.3.1-3.2 | |
| 21–22 | igualdade e normalização | adotada→P54.2.3.3-3.4 | nota de limite ausente |
| 23 | restrições | adotada→P54.2.4.1 | |
| 24 | inferência | adotada→P54.2.5.1 | |
| 25–26 | construção, inferência de literal | adotada→P54.2.6.1 | |
| 27 | repetição `[v; N]` | adotada→P54.2.6.3 (**MISSING** no código) | |
| 28 | sem clonagem oculta | adotada→P54.2.6.3 | parte de 27 |
| 29 | arrays gerados em runtime | adotada→P54.2.6.5 | |
| 30–31 | ownership, mover array inteiro | adotada→P54.2.7.1 | |
| 32–33 | projeção de elemento; partial moves | adotada→P54.2.7.2 (DEVIATES: flag `--partial-moves` fora da spec) | design §33 "first-implementation rule" ≠ regra rev 5 |
| 34 | NeedsDrop | adotada→P54.2.7.3 | |
| 35 | inicialização parcial | adotada→P54.2.6.2, P54.2.7.4 | cleanup parcial UNTESTED |
| 36 | FixedAddress | adotada→P54.2.7.5 | |
| 37 | Copyable/Movable | adotada→P54.2.7.5 | discrepância `ty::is_copy`/`Slice<T>` registrada no banner |
| 38 | indexação | adotada→P54.2.8.1 | |
| 39 | bounds em compile-time | adotada→P54.2.8.2 (PARTIAL) | só índice literal + comprimento concreto |
| 40 | bounds em runtime | adotada→P54.2.8.1 | UNTESTED |
| 41 | slicing | adotada→P54.2.8.3 | |
| 42 | comprimento | adotada→P54.2.8.4 | |
| 43 | arrays como argumentos | adotada→P54.2.9.3 | fixed_array_abi.tn |
| 44 | ABI | adotada→P54.2.9.1, P54.2.9.3 | overflow de layout (G1) |
| 45 | FFI | adotada→P54.2.9.2 + Phase 49 §3.4 | |
| 46–47 | const generics × controle de fluxo e meta | adotada→P54.2.10.* | |
| 48 | considerações de code-size | informativa | |
| 49–55 | guia de API genérica, dinâmico×fixo, exemplos | informativa (sem regra) | exemplos §52–55 não usados como testes verificados |
| 56 | segurança genérica e zero length | adotada→P54.2.8.2 (comprimento simbólico não erra na declaração) | verificação pós-substituição ausente |
| 57 | diagnósticos | adotada→spec §4 | mensagem "normalization limit" (§57) ausente |
| 58 | reflexão (`meta.array_length`…) | **adiada**→P54.2.8.4 ("not frozen here") | nenhuma API existe; compilador preserva metadados |
| 59 | compatibilidade futura SIMD | informativa | |
| 60 | contratos matemáticos existentes | adotada→P54.2.12.1 (C5) | |
| 61 | questões abertas | resolvidas no ledger rev 3 (P54-01..13); abertas P54-09/11 | |
| 62 | decisões a congelar (25) | adotada→spec §9 | |
| 63–64 | arquitetura/lowering | adotada→spec §2.9.3; modelo concreto vive em `ty::const_generic` | |
| 65 | relação com fases anteriores | adotada→spec §5 obrigações cross-phase | nenhuma fase congelada revisada |
| 66 | ordem de implementação | superada por spec §6 / plano ad hoc | |
| 67 | testes requeridos | parcial (spec §7 lista; `.tn` negativos ausentes — phase-54 G6) | |
| 68 | posição final | adotada | |
| Rev 2 additions | aceitação | adotada | |
| Rev 3 ledger §1–5 | numeração, P54-01..13, núcleo, conflitos C1–C7, obrigações | adotada→spec §0, §9, §10, §5 | C5/C7 sem verificação de regressão automatizada |

## Conflitos / lacunas

1. **Grafia canônica `Array<T,N>`** (design §6, spec §2.1.2): sem implementação; o design tolera `[T;N]`, mas nunca previu que `Array<T>` seria uma struct de biblioteca (Phase 50) já nomeada `Array`.
2. **Reflexão §58**: design dá nomes (`meta.array_length`); spec não congela; código não tem. Aberta.
3. **Design rev 3 vs spec rev 5**: E5408/`--partial-moves` não aparecem no design; é lacuna do design (spec vence por precedência).
4. **Design §33/§39**: "compile-time known index" move aceito; spec §2.7.2 rev 5 reverte para rejeitado até o sub-place existir (registrado pelo próprio banner).
