# Auditoria — Phase 46 Enums definidos pelo usuário, `match` completo, extração condicional

## 0. Cabeçalho

- spec: `docs/plans/phase-46-patterns-enums.md`, Revision 18 ("frozen"). 394 linhas; banner de status ocupa as linhas 3–4 (rev-history + status misturados, ~12 KB).
- banner (1ª frase de `Implementation status`): "Partial (G07 core: user-defined enum construction `Enum.Variant(args)`, tag-`i32`+max-payload layout, `Rvalue::EnumCtor`, `HasVariant`/`Payload` with `VariantRef::User` ...".
- designs: `docs/design/phase_46_union.md` (§12–§45), `docs/design/typednative_phase_46_user_defined_enums_full_match.md` (§1–§37); `typednative_design_option_result_try_else_rev1.md` (nota rev 17, ver design-*.md).
- código verificado: `crates/parser/src/pat_ty.rs` (`parse_pattern`, `parse_pattern_atom`), `crates/parser/src/stmt.rs` (E4612, `if (let …)`), `crates/ast/src/node.rs` (`PatKind`, `StmtKind::Match/IfLet`), `crates/ty/src/check.rs` (`record_enum_attrs`~712, `record_enum_repr`~3910, `check_match_exhaustive`~5612, `check_rejection_obligation`~5812, `check_pattern`~6150, `resolve_contextual_value`~11105), `crates/ty/src/layout.rs` (`enum_layout`, `enum_layout_truncated`), `crates/hir/src/lower.rs` (`lower_match`, `lower_match_arms`, `lower_conjuncts`, `scrutinee_read_init`), `crates/mir/src/lower.rs` (E2509), `crates/analyses/src/mir_ownership.rs` (E2507/E2508), `crates/analyses/src/mir_drops.rs`.
- testes: `tests/enums` (85 `.tn`), `tests/patterns` (1), `tests/optional` (8), `tests/result` (7), `tests/move/pattern_move_*` (7), `tests/typecheck/contextual_*` (5), `tests/lexer/deferred_pattern_move.tn`; Rust: `crates/driver/tests/codegen.rs` (`check_both` diferenciais), unit tests em `crates/ty/src/check.rs`.

## 1. Inventário de regras

Numeração: a spec só numera §6 (invariantes 1–9) e §5 (estágios 1–10); demais bullets de §2 = `P46.2.uK`.

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P46.2.u1 | `enum` fieldless e tuple-payload | §2 | OK | `check.rs:record_enum_attrs`; `tests/enums/fieldless_round_trip.tn`, `payload_iflet.tn` | |
| P46.2.u2 | variantes *structured* (`.Move { x, y }`) | §2, design full §13 | OK (rev 21, A46-06) | Snapshot 2026-10-11: MISSING (`pat_ty.rs:parse_pattern_atom` não tratava `{` após `.Variant`). Rev 21: `item.rs:parse_enum`, `expr.rs:parse_postfix`, `pat_ty.rs`, `ty/check.rs:check_variant_struct_lit`, `hir/lower.rs`; `tests/enums/struct_variant_*.tn`; banner admite "structured variant declarations are themselves unparsed" | spec §2 lista como in-scope; não há diagnóstico dedicado (cai em erro de sintaxe genérico) |
| P46.2.u3 | recursão exige indirection | §2 | PARTIAL | `layout.rs:enum_layout_truncated` → E0701/E0801 só em codegen; comentário em `layout.rs:325` admite "no existing phase rejects" | rejeição tardia, sem diagnóstico semântico na fase 46; sem teste `tests/enums` |
| P46.2.u4 | `@repr(u8)` só em fieldless; capacidade; duplicata | §2, E4608 | OK | `check.rs:record_enum_repr`; `tests/enums/repr_{payload_error,duplicate,capacity,discriminant}.tn` | |
| P46.2.u5 | discriminantes explícitos (`A = 3`) | §2 | MISSING | sem "discriminant" em `crates/parser/src/item.rs`/`ast/node.rs`; só largura via `@repr` | forma `= n` não tem diagnóstico próprio |
| P46.2.u6 | `meta.enum_index/count/variants` (rev 21: `E.variant_count()` / `E.variant_index_of`) | §2 | OK (rev 21) | só `E.variant_count()` / `E.variant_index_of()`: `ty/src/meta.rs`; `tests/enums/variant_count*.tn`, `generic_variant_count.tn`; `for type V of E.Variants` DEFERRED (banner) | spec §2 cita `meta.enum_index/variants`; superfície real é outra |
| P46.2.u7 | `match` exaustivo (stmt **ou expressão**) | §2, §6.1 | PARTIAL | só statement: `ast/node.rs:StmtKind::Match` (835); nenhum `ExprKind::Match`; design full §11 "Match is an expression" | forma-expressão MISSING |
| P46.6.1a | exaustividade sobre enum de usuário | §6.1 | OK | `check.rs:check_match_exhaustive` (E0311); `tests/enums/match_nonexhaustive*.tn` | |
| P46.6.1b | exaustividade sobre `Optional`/`Result`/`bool`/inteiros/tuplas | §6.1, design full §31 | MISSING | `check_match_exhaustive` retorna cedo se `!TyKind::Enum`; `hir/lower.rs:lower_match_arms` trata último arm não-literal como fallback incondicional | **silencioso**: `match opt { some(x) => … }` aceito e roda o corpo também para `none`; `match n { 1 => … }` aceito sem arm de fallback. Ver §6 G1 |
| P46.6.1c | arm específico inalcançável é erro (E4602); `else` redundante permitido | §6.1, §7 | OK | `check.rs:check_match_exhaustive` (E4602); `tests/enums/match_unreachable_*.tn`, `else_unreachable_after_else.tn` | |
| P46.2.u8 | `else` como arm de fallback; `_` só sub-padrão | §2 | OK | `MatchArm::is_else` (`node.rs:1140`); `tests/enums/else_*.tn` | |
| P46.2.u9 | guards conservadores | §2, §5.5 | OK | `check.rs:check_match_exhaustive` (`contributes`); `tests/enums/guard_*.tn` | |
| P46.2.u10 | padrões literal | §2 | PARTIAL | `PatKind::Literal` int/bool/char; E4613 p/ string; `tests/enums/literal_*.tn` | `float` não produzido pelo parser; sem exaustividade de literal (G1) |
| P46.2.u11 | padrões *range* | §2, design full §18 | OK | `PatKind::Range` (`pat_ty.rs`, rev 19), check E0314/E0301, lowering `lo <= v && v <= hi`; rev 28 aceita o literal negativo nu como o range inclusivo degenerado | `tests/enums/range_match.tn`, `range_empty_exclusive.tn`, `range_nonint_scrutinee.tn`, `range_no_fallback.tn`, `range_open_form.tn`, `tests/patterns/negative_literal_pattern.tn` (S26) |
| P46.2.u12 | selecao de variante por `.` lider | §2, §6.7 | OK | `parse_pattern_atom`: `some(...)` e o padrao canonico de `Optional` e `none` nao leva payload; qualquer outro `Variant(...)` nu emite E4601 (`write .Variant(...)`) e o corpus usa `.Variant` | `bare_variant_pattern_rejected.tn`, `bare_variant_pattern_requires_the_leading_dot` |
| P46.2.u13 | `let` explícito introduz binding; identificador nu em `match` não liga | §2, design full §12/§13.3 | DEVIATES | `pat_ty.rs`: identificador nu → `PatKind::Binding`; nenhum ramo `Keyword::Let` em padrão; `tests/enums/dot_variant_match.tn` usa `.Word(s)` | design full diz "bare identifiers do not bind"; spec §2 diz "explicit `let` bindings". Código segue forma sem `let` |
| P46.2.u14 | shorthand `.Move { let x, let y }` | §2 | OK (rev 21) | ver P46.2.u2; `let x` é átomo de padrão (`pat_ty.rs`); `tests/enums/struct_variant_run.tn` | |
| P46.2.u15 | binding nu em condicional = extração canônica, nunca seleção | §2, §6.7 | OK | `check.rs:check_pattern` ramo `Binding` + `extraction_target_of`; `tests/enums/extraction_target_iflet.tn`, `dot_const_binding.tn` | |
| P46.6.4a | `@extraction_target` ≤ 1 por enum (E4604) | §6.4 | OK | `check.rs:record_enum_attrs`; `extraction_target_duplicate.tn` | |
| P46.6.4b | payload único canônico (E4605) | §6.4 | OK | idem; `extraction_target_multi_payload.tn`, `extraction_target_fieldless.tn` | |
| P46.6.4c | uma camada, sem recursão; valor pós-substituição | §6.4, §5.4 | PARTIAL | `check.rs:enum_variant_payload_subst` (pós-subst.); camada única por construção | sem teste `Result<User?,E>` → `User?` na fase 46 (§8 pede); sem teste de target genérico |
| P46.6.4d | E4606 placement inválido | §7 | OK | `check.rs:record_enum_attrs` + ramo `"extraction_target"|"must_handle"` (~4102); `extraction_target_placement.tn` | |
| P46.6.5a | rejeição requerida sse `R(P) ∩ H(T) ≠ ∅`; `else {}` basta | §6.5 | OK | `check.rs:check_rejection_obligation` (E4603); `must_handle_missing_rejection.tn` | só domínio externo (conforme spec) |
| P46.6.5b | `else if` sem `else` final não satisfaz | §6.5 | OK | `has_rejection_path`; `must_handle_elseif_unterminated.tn`, `extraction_target_elseif.tn` | |
| P46.6.5c | `while (let)` com `@must_handle` rejeitável → E4607 | §5.7 | OK | `check_rejection_obligation(is_while)`; `must_handle_while.tn`, `extraction_target_while.tn` | |
| P46.6.2 | um único `TypedPattern`; normalização canônica antes do lowering | §6.2, §3 | DEVIATES | não existe tipo `TypedPattern`; `ast::PatKind` é consumido por `ty` (tabelas `pattern_extraction`, `pattern_payload_tys`) e por `hir/lower.rs:lower_conjuncts` | semântica equivalente, estrutura diferente do §3; spec §3 "Data model" descreve artefato inexistente. `Struct` e `Tuple` listados no typed sum; struct aninhado → E0401 |
| P46.6.3 | RHS avaliado exatamente uma vez | §6.3 | UNTESTED | `hir/lower.rs:lower_match` / `scrutinee_read_init` (temp único); sem fixture de contagem de efeitos (§8 pede) | |
| P46.6.6a | `move` do scrutinee inteiro antes da seleção | §6.6, §2 | UNTESTED | expressão `move(x)` genérica em `hir/lower.rs`; nenhum `.tn` com `if (let … = move …)` ou `match (move …)` (rg em `tests`) | design §29; sem fixture em `tests/enums` |
| P46.6.6b | `move` de padrão segue partial-move (Ph.28) | §6.6, rev 16 | OK | `Rvalue::MovePayload` (`mir/data.rs`), E2507/E2508 (`mir_ownership.rs`), E2509 (`mir/lower.rs:1709`); `tests/move/pattern_move_*.tn`; gate E0011 `tests/lexer/deferred_pattern_move.tn` | `move` aninhado/não-local = E2509 (DEFERRED explícito) |
| P46.6.6c | destruição exatamente-uma-vez em toda path (return/break/continue) | §6.6, §8 | PARTIAL | drop glue por enum: `mir_drops.rs:produced_owned` (EnumCtor); `enum_scope_drop.tn`, `enum_nested_drop.tn`, `pattern_move_drop.tn` | sem fixture de early-exit (`return/break/continue` em arm) nem de contagem em caminho de rejeição |
| P46.6.8a | `none` valor ≠ `Uninitialized` | §6.8 | UNVERIFIED | `tests/optional/none.tn` existe; regra pertence a Ph.45 | não auditado aqui |
| P46.6.8b | sem conhecimento de enum de biblioteca arbitrário | §6.8, §5.9 | DEVIATES | `PatKind::Result{is_ok}`, `VariantRef::ResultOk` fixos no compilador; std não declara `@extraction_target`/`@must_handle` (rg `*.tn`: só tests/enums) | estágio 9 "Result migration" não feito: `Result`/`Optional` ainda hard-wired |
| P46.5.8 | `T?` participa via alvo sintético; extração de 1 camada | §5.8 | OK | `check_pattern` ramo `some`/Binding; `tests/optional/iflet_some.tn`, `while_let_stateful.tn` | |
| P46.5.1 | gramática `if (let …)`/`while (let …)` parentizada; legado shim | §5.1 | OK | `parser/stmt.rs:511/650`; `tests/enums/paren_*.tn`, `paren_iflet_malformed.tn` | forma legada sem diagnóstico de deprecação (sem erro, por design) |
| P46.5.5 | alvo constante/valor em forma explícita (path qualificado) — E4609 | §4, §7 | MISSING | `pat_ty.rs:678` SPEC-GAP; E4609 sem emissor; `tests/enums/dot_const_binding.tn` prova só que identificador nu liga | regra de §4 ("constants/paths use an explicit distinct form") sem superfície; E4609 declarado e inalcançável |
| P46.5.10 | backends equivalentes (C/LLVM) | §6/§8 | OK | `crates/driver/tests/codegen.rs` (`check_both`, 6 menções fase 46) + `tests/enums/*.expected` | |
| P46.2.u16 | `.Variant` construção shorthand (rev 18) | §5 delta, E0208/E0307/E0301/E0306 | OK | `check.rs:resolve_contextual_value`; `tests/enums/dot_variant_*.tn`, `tests/typecheck/contextual_value_{not_enum,unresolved,payload,unknown_variant}.tn` | |
| P46.2.u17 | or-patterns (E4611), nested; condicional | §3 rev 6/12 | OK | `check.rs` E4611 (~6451); `tests/enums/or_pattern_*.tn` (≈20) | |
| P46.2.u18 | E4601 nome ambíguo | §7 | OK | `check.rs:~5955`; `ambiguous_variant_{binding,match}.tn` | só raiz do padrão (decisão registrada rev 15) |
| P46.2.u19 | `T??`, multi-payload, `@non_exhaustive` | §2 non-goals/§12 | DEFERRED | §12 abertas; sem código | confirmar: multi-payload tem diagnóstico (E4605); `T??` sem diagnóstico verificado → UNVERIFIED |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4601 | §7 | `check.rs:~5978` | `tests/enums/ambiguous_variant_*.tn` | OK |
| E4602 | §7 | `check.rs:5562,5628,~5780` | `match_unreachable_*`, `guard_unreachable_after_wild`, `else_unreachable_after_else`, `or_pattern_unreachable_*` | OK |
| E4603 | §7 | `check.rs:5869` | `must_handle_missing_rejection`, `must_handle_elseif_unterminated` | OK |
| E4604 | §7 | `check.rs:746` | `extraction_target_duplicate` | OK |
| E4605 | §7 | `check.rs:760` | `extraction_target_multi_payload`, `_fieldless` | OK |
| E4606 | §7 | `check.rs:725,4111` | `extraction_target_placement` | OK |
| E4607 | §7 | `check.rs:5855` | `must_handle_while`, `extraction_target_while` | OK |
| E4608 | §7 | `check.rs:3931,3961,3976` | `repr_payload_error`, `repr_duplicate`, `repr_capacity` | OK |
| E4609 | §7 | nenhum (só comentário `pat_ty.rs:685`) | `dot_const_binding.tn` (prova de não-disparo) | declarado, nunca emitido — MISSING/inalcançável |
| E4610 | §7 | nenhum (rg em `crates`: 0 ocorrências) | nenhum | declarado e nunca emitido; obrigações de move cobertas por E2507/E2508/E2509 (códigos de outras fases) |
| E4611 | §7 | `check.rs:6451` | `or_pattern_binding_mismatch`, `or_pattern_nested_binding_mismatch` | OK |
| E4612 | §7 | `parser/stmt.rs:742` | `else_guard_rejected` | OK |
| E4613 | §7 | `check.rs:5937` | `literal_string_unsupported` | OK |
| E0311 | §7 (split) | `check.rs:5756` | `match_nonexhaustive*`, `else_nonexhaustive`, `guard_nonexhaustive` | OK só para enum de usuário (G1) |
| E0208/E0307/E0301/E0306 | §5 rev 18 | `check.rs:11099,11144; 1993,4909,15853` | `dot_variant_unknown/arity`, `contextual_value_*` | OK (E0306 em `typecheck/`, não em `enums/`) |
| E2509 | rev 16 (Ph.28) | `mir/lower.rs:1709–1738` | `move/pattern_move_{nested,nonlocal}_unsupported` | OK; órfão em relação ao bloco §7 (outra fase) |
| E0401 | rev 12/15 | pré-existente | `nested_pattern_rejected.tn` | OK |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial (G07 core …)" | verdadeira | itens MISSING/PARTIAL em §1 |
| rev 4/5: E0311 para enum de usuário; "`Optional`/`Result` stay lenient" | verdadeira, **e é o defeito G1** | `check_match_exhaustive` retorna se não-enum; banner descreve como estado, não como lacuna |
| rev 8: `else` arm; E4612 | verdadeira | `parser/stmt.rs:742`, `MatchArm::is_else` |
| rev 9: forma parentizada + shim legado | verdadeira | `parser/stmt.rs:511–513,650–652` |
| rev 10: pretty-printer canônico `.` | não verificado | `pretty` não lido (UNVERIFIED) |
| rev 11: drop glue + trace GC já preciso | verdadeira (drop); trace não lido | `mir_drops.rs:produced_owned`; `enum_nested_drop.tn` |
| rev 13: `@extraction_target`/`@must_handle`, E4603–E4606 | verdadeira | `check.rs:712–775` |
| rev 14: `variant_count`/`variant_index_of`, `E.Variants` deferido | verdadeira | `meta.rs`; testes `variant_count*.tn` |
| rev 15: `PatKind::Literal`, E4613, E4601, E4609 inalcançável | verdadeira | ver §2 |
| rev 16: `MovePayload` atrás de `--partial-moves`, E2509 | verdadeira | `mir/lower.rs:1693`; `deferred_pattern_move.tn` |
| rev 18: shorthand `.name`, fecha P51-09 | verdadeira (código); P51-09 fora do escopo | `resolve_contextual_value` |
| "Remaining Not started: … nested struct patterns, range patterns, conditional-position guards" | verdadeira | `nested_pattern_rejected.tn`; sem `PatKind::Range` |
| (omitido do banner) match como expressão, `let` em padrões, identificador nu em match, exaustividade p/ não-enum, recursão por indirection | **lacuna do banner** | §1 |

## 4. Design ↔ spec

- Lacunas de spec (design diz, spec não cobre/contradiz):
  - design full §12–§13: padrões de teste vs `let`; "bare identifiers do not bind" — spec §2 repete "explicit `let` bindings" mas o código adota binding nu (P46.2.u13). Conflito spec↔código ↔ design.
  - design full §18 range patterns, §23 lowering por dense/sparse switch, §30 recursive enums, §29 métodos/interfaces em enum: spec só lista de forma resumida.
  - design union §29 `if (let v = move result)`: spec cobre; nenhum teste.
  - design union §19–§22 conversão `Optional`: fora do escopo da spec §2 ("native Optional" listado) mas sem estágio próprio testado nesta fase.
- Spec contradiz design: §2 "match … statement or expression" vs implementação statement-only (a spec concorda com o design; código diverge).
- Spec §3 modela `TypedPattern`/`PatternContext`; design full §34 "compiler representation" é sugestão; nenhum tipo correspondente existe (P46.6.2).
- §12 decisões abertas: 1–6 ainda abertas; nenhum código assume resposta, exceto #2 (fechada na rev 17: `?` removido) e #3 (`@must_handle` já com o nome final no código).

## 5. Qualidade da spec (0/1/2)

| Item | Nota | Falta |
|---|---|---|
| modelo de dados concreto | 1 | §3 descreve `TypedPattern`/`CanonicalExtraction` que não existem; modelo real é `ast::PatKind` + tabelas `pattern_extraction`/`pattern_payload_tys` |
| algoritmo por pass não trivial | 1 | cobertura sobre domínio externo detalhada só em deltas; falta algoritmo da árvore de decisão (`lower_conjuncts`) e custo O(2^k) de guard |
| exemplo trabalhado atravessando estágios | 0 | nenhum fonte→AST→HIR→MIR→C/LLVM |
| tabela de erros completa | 1 | E4609/E4610 sem emissor; E0311/E0208/E0307/E0306/E2509 fora do bloco §7 |
| interfaces entre estágios | 1 | §4 só em prosa por consumidor; sem pré/pós-condição |
| critérios de aceite objetivos | 1 | §9 genérico ("24 regras do design"); deltas têm listas de fixtures, mas sem mapa regra→teste |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| G1 `match` sobre `Optional`/`Result`/`bool`/inteiro/tupla sem checagem de exaustividade; o último arm não-literal vira fallback incondicional (miscompila `match opt { some(x) => … }` p/ `none`) | impl-defect | P46.6.1b | **alta** | `ty/check.rs:check_match_exhaustive`, `hir/lower.rs:lower_match_arms` |
| G2 recursão de enum por valor só falha no backend (E0701/E0801) / `enum_layout` "no existing phase rejects" | impl-defect | P46.2.u3 | média | `ty` (layout/check) |
| (**fechado**, A46-03) O parser aceitava `Variant(...)` nu (shim legacy) e selecionava a variante; agora emite E4601 com a correcao `.Variant(...)` (exceto `some`, padrao canonico de `Optional`, e `none`), e os fixtures foram migrados para a forma com `.` | spec-defect / impl-defect | P46.2.u12 | media | parser, Fase 46 |
| G4 `let` em padrão não parseado; spec/design exigem; divergência não registrada como DEVIATES na spec | spec-defect | P46.2.u13/u14 | média | spec 46 (decidir), parser |
| G5 match como expressão ausente | impl-defect | P46.2.u7 | média | parser/ty/hir |
| **CORRIGIDO 2026-10-25 (rev 21, A46-06)**: variantes estruturadas e `E.variant_*` (ver ledger closed.tsv). G6 original: variantes estruturadas (`V { x: i32 }` é E0002) e `meta.enum_variants` (a fase 46 §4 ainda nomeia `meta.enum_*`; a rev 14 escolheu `E.variant_count()`/`variant_index_of`) ausentes; range patterns entregues (rev 19) | impl-defect (feature) | P46.2.u2,u5,u6,u11 | média | Fase 46 follow-up |
| G7 estágio 9 (Result migration) não feito: `Result`/`Optional` hard-wired | impl-defect | P46.6.8b | média | `ty`/`hir`, std |
| G8 sem testes: RHS exatamente uma vez, `move` do scrutinee inteiro, early-exit/destruição em rejeição, `Result<User?,E>` | test-missing | P46.6.3, 6.6a, 6.6c, 4c | média | 2026-11-01 |
| G9 E4609 e E4610 declarados, sem emissor | spec-defect | §7 | baixa | spec 46 |
| G10 banner/rev-history misturados em 2 linhas de ~12 KB | spec-defect | — | baixa | restruturação v2 |
| G11 `match` sobre enum com payload: sub-padrão literal ou enum aninhado não entra na cobertura; a cobertura era por variante externa (`.Pair(a, 0)` com `.Circle` e `.Move(.Up, let n)` sem `Down` eram aceitos sem E0311, contra `Coverage(T, P)` §2) | impl-defect | P46.6.1b; §2 Coverage | **alta** | `ty/check.rs:check_enum_match_exhaustive` (matriz de utilidade, `cover_useful`) |
| G12 padrão de variante com campo desconhecido (E0206) ou variante desconhecida (E0208): os bindings do braço ficavam `unknown`, e o uso deles gerava E0301 em cascata (`.Full { h: let h, nope: let n } => h + 1`) | impl-defect | P46.2.u14 | baixa | `ty/check.rs` (padrão de variante, `Error` nos bindings) |
| G13 variante com payload escrita com `.` inicial (`.Circle(3)`, `.Move { x: 10, y: 20 }`) dava E0304/E0306 ou E0002, não o E0307 único de P46.2.u16 | impl-defect | P46.2.u16 | baixa | parser (`parse_primary`, `Punct::Dot`) |

## 7. Dados de conversão para o formato v2

- Mover para `docs/status/phase-46.md`: linha 3 (rev-history, revs 2–18) e linha 4 inteira (Implementation status); blocos `> G07 core delta (rev 2/3/6–12/15/16)` em §5 (linhas 81–109) e §8 (linhas ~210–330); parágrafos "Diagnostic split (rev 5)" e "Rev 8 freezes" em §7 são normativos, ficam na spec (mover só a narrativa de revisão).
- Mapa de código p/ regras não-OK:
  - G1: `ty/src/check.rs:check_match_exhaustive` (hoje só `TyKind::Enum`); estender a `Optional` (`some`/`none`), `Result` (`Ok`/`Err`), `bool`, inteiros (precisa range/else), tuplas; HIR `lower_match_arms` usa "último arm não-literal = fallback" — deve ser rede de segurança só após prova de cobertura. Tipos: `VariantCoverage`, `MatchArm::is_else`.
  - u13/u14: `PatKind::Binding{access,name}` (`ast/node.rs`) precisa de um nó/flag `introduced_by_let`; `PatKind::Struct{path, fields}` já existe para struct (sem lowering).
  - u11: criar `PatKind::Range{lo,hi,inclusive}`; check E0314/E0301; lowering `lo <= v && v <= hi` em `hir/lower.rs:flat_pattern_test` e `lower_conjuncts`.
  - u7: `ExprKind::Match` (não existe), reuso de `check_match_exhaustive` e `lower_match` com valor de resultado.
- Exemplo trabalhado sugerido: `enum Res { @extraction_target Good(i32), @must_handle Bad(i32) }` + `if (let v = r) { … } else { … }` → `PatKind::Binding` + `tables.pattern_extraction` → `Stmt::If`/`Payload` em HIR → `HasVariant`/`Payload` MIR → C/LLVM (`tests/enums/extraction_target_iflet.tn`).
- Incógnitas p/ spike: (a) semântica de `T??` (aberta §12.1); (b) custo de duplicação de cauda em guards (`lower_match_arms`, O(2^k)); (c) como exaustividade de inteiros/ranges interage com literais (algoritmo de intervalos, não implementado).

## Resumo (contagens)

OK 22 · UNTESTED 2 · PARTIAL 6 · MISSING 6 · DEVIATES 4 · STALE 0 · DEFERRED 1 · UNVERIFIED 2 (total 43 linhas de regra).
