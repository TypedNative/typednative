# Auditoria de design — `phase_46_union.md` (Enums, match completo e extração condicional, rev 2)

Spec destino: `docs/plans/phase-46-patterns-enums.md` (rev 18); detalhe por regra em `docs/audit/phase-46.md`. Destinos: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`.

| § | Decisão do design | Destino | Observação |
|---|---|---|---|
| 1–2 | Objetivo / metas (um compilador de padrões; extração desacoplada de `Result`) | adotada→P46 §1, §6.2 | modelo único existe só de fato (`ast::PatKind` + tabelas); sem `TypedPattern` (P46.6.2 DEVIATES) |
| 3–4 | Enums nominais fieldless/tuple/estruturado | adotada→P46.2.u1; estruturado=não implementado (P46.2.u2) | |
| 5 | Representação tag+payload/elisão/niche/packing | adotada→P46 §2 (impl-choice) | só tag-`i32` + payload máximo (`ty/layout.rs:enum_layout`); otimizações não implementadas (livre) |
| 6 | Enums recursivos exigem indireção | adotada→P46.2.u3 | **PARTIAL**: falha só no backend (E0701/E0801) |
| 7 | `match` | adotada→P46.2.u7 | só statement; forma-expressão ausente |
| 8 | Exaustividade e `else` | adotada→P46.6.1a/c; P46.6.1b MISSING | exaustividade só p/ enum de usuário; Optional/Result/int/bool silencioso |
| 9 | "Patterns test. `let` introduces bindings" | **não adotada** (código diverge) | `pat_ty.rs` não parseia `let` em padrão; identificador nu liga. Spec §2 repete a regra, o código não. Conflito não registrado |
| 10 | Literais e ranges | literais: adotada (rev 15); ranges: **não adotada** | `PatKind::Range` inexistente (P46.2.u11) |
| 11 | Guards conservadores | adotada→P46.2.u9 | custo `O(2^k)` documentado (rev 7) |
| 12–17 | Extração condicional, `@extraction_target`, restrições, uma camada, padrões variante explícitos, gramática | adotada→P46.6.4a–d, P46.5.1 | OK por testes `tests/enums/extraction_target_*`; teste "uma camada" `Result<User?,E>` ausente |
| 18 | Match × padrões condicionais compartilham motor | adotada→P46.6.2 | por conversão `PatKind` único |
| 19–22 | `Optional` nativo, extração, Optional ≠ Uninitialized, coerção `T → T?` | adotada→P46.5.8, P46.6.8a | `T → T?` verificado (`tests/optional/iflet_some.tn`); `T? → T` rejeitado: não verificado; `T??` aberto |
| 23–26 | `@must_handle`, terminologia, cobertura de rejeição, `else if` | adotada→P46.6.5a–c | OK (E4603/E4607) |
| 27 | Cobertura só no domínio externo | adotada→P46 §5.5 | `check_rejection_obligation`/`conditional_matched` |
| 28–31 | Modos de acesso, move do scrutinee, move de padrão, resumo | adotada→P46.6.6a–c | whole-scrutinee `move`: **sem teste**; pattern move rev 16 com `--partial-moves` |
| 32–33 | Temporários / sem dupla destruição | adotada→P46.6.6c | testes de drop só de escopo; **sem** early-exit / rejeição |
| 34 | `while (let)` | adotada→P46.6.5c (E4607) | OK |
| 35 | Escopo de `Result` | adotada→P46 §5.9 | **não implementada** (Result hard-wired) |
| 36 | Sem protocolo geral de extração | adotada→P46 §12.2 (rev 17) | |
| 37 | Compatibilidade de metadados de extração | adotada→P46 §6.9 | sem verificação/ferramenta; documental |
| 38–40 | Representação do compilador, lowering, ordem de avaliação | adotada em substância (impl livre) | árvore de decisão recursiva em `hir/lower.rs:lower_conjuncts` |
| 41 | Diagnósticos | adotada→P46 §7 | E4609/E4610 declarados e nunca emitidos |
| 42 | Migração do parser | adotada→P46 §5.1 / rev 9–10 | forma legada sem `.` mantida como shim **sem diagnóstico de depreciação** (viola invariante 7) |
| 43–44 | Plano e testes de aceitação | parcial | §44 lista 13 categorias; faltam: RHS-uma-vez, whole move, early exit, `Result<User?,E>` |
| 45 | 24 regras normativas | parcial | regras 7 (`.` obrigatório) e 14 (modo de move de padrão) com desvios; ver phase-46 §1 |
| 46 | Decisões em aberto | aberta | spec §12 reproduz; #2 fechada rev 17 |
| 47 | Posição final | — | — |

Conflitos a registrar: (a) `let` em padrão (design §9 vs código); (b) exaustividade restrita a enum de usuário (design §8 vs `check_match_exhaustive`); (c) forma legada `Variant(...)` sem `.` permanece (design §9/invariante 7).
