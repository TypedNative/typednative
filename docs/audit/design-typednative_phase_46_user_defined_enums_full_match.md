# Auditoria de design — `typednative_phase_46_user_defined_enums_full_match.md` (Enums definidos pelo usuário + `match` completo)

Spec destino: `docs/plans/phase-46-patterns-enums.md` (rev 18). Relatório de regras: `docs/audit/phase-46.md`. Este design é o mais **anterior** (37 seções); `phase_46_union.md` o consolida/estende em extração condicional, e a spec cita só o segundo ("from `docs/design/phase_46_union.md` rev 2"). Onde os dois divergem, a spec 46 só segue o *union*.

| § | Decisão | Destino | Observação / conflito |
|---|---|---|---|
| 1 | Objetivos | adotada→P46 §1 | — |
| 2 | Modelo de enum (fieldless/payload/estruturado) | adotada parcialmente | estruturado `.Move { x, y }` não parseado (phase-46 P46.2.u2) |
| 3 | Identidade nominal | adotada→P46 §3 (`VariantDeclId`) | `VariantDecl` sem campo de discriminante; identidade via `DefId` |
| 4 | Construção `Enum.Variant(args)` e `.Variant` | adotada (rev 2, rev 18) | OK |
| 5 | Representação (tag/payload, niche) | adotada→impl livre | só tag-i32 + payload máximo; sem niche/packing |
| 6 | Sem conversão enum→inteiro | adotada por construção (unificação de tipos) | **UNTESTED**: nenhum fixture compile-fail enum→`i32` em `tests/enums` |
| 7 | `@repr(u8)` + **discriminantes explícitos** (`Hello = 10`) | parcial | `@repr(iN/uN)` OK (E4608, `check.rs:record_enum_repr`); sintaxe `= n` **ausente** (`VariantDecl` sem discriminante; `parser/item.rs` `parse_enum`) — spec §2 diz "explicit discriminants for fieldless enums only" |
| 8 | Enums fechados | adotada→P46 §2 | `@non_exhaustive` fora de escopo (spec §2) |
| 9 | `match` exaustivo | adotada→P46.6.1a | só enum de usuário; demais tipos silenciosos (phase-46 G1) |
| 10 | `else` é o arm de fallback | adotada→rev 8 | OK; E4612 |
| 11 | `match` é expressão (`return match (self) { .North => .South … }`) | **não adotada** | `StmtKind::Match` só; arms só em forma de bloco `=> { … }` (`MatchArm.body: Block`); exemplos de §11 e §29 não compilam |
| 12 | Bindings explícitos com `let` em padrões | **não adotada** | `pat_ty.rs` não parseia `let`; identificador nu liga — contradiz §13.3 "Bare identifiers do not bind" |
| 13 | Padrão estruturado (`.Move { x: 0, let y }`, shorthand) | **não adotada** | só `PatKind::Struct` p/ structs; sem lowering aninhado (E0401) |
| 14 | Padrões posicionais de variante | adotada→rev 10 | `.V(a, b)` OK |
| 15 | Wildcard `_` | adotada | OK |
| 16 | Padrões aninhados | adotada parcialmente (rev 12) | variante/tupla/Or/literal; struct aninhado → E0401 |
| 17 | Literais | adotada (rev 15) | string = E4613 |
| 18 | **Range patterns** | **não adotada** | sem `PatKind::Range` |
| 19 | Guards | adotada→rev 7 | — |
| 20 | Ordem de arms | adotada→E4602 | OK |
| 21–22 | Acesso do match (read/write/move) e herança de modo por bindings | adotada em parte | `read` default OK; `write` match: sem teste; `move` match: rev 16 sob `--partial-moves` |
| 23 | Lowering (dense/sparse/enum/structured) | adotada→impl livre | sequência de `If` + árvore recursiva; sem `switch`/tabela; sem requisito observável |
| 24–25 | Introspecção `meta.enum_index` | **superada por** rev 14 | spec expõe `E.variant_count()` / `E.variant_index_of("Name")` (receptor-tipo), não `meta.enum_index(Direction.North)`; nomes divergem do design |
| 26 | Índice ≠ discriminante | adotada→P46 §2 (lexical) | sem teste com discriminante explícito (a sintaxe não existe) |
| 27 | Iteração `for type V of E.Variants` | **aberta/DEFERRED** | banner rev 14 |
| 28 | Conversão ordinal runtime não implícita | adotada por omissão | — |
| 29 | Métodos e interfaces em enum | adotada (Fases 24/48) | `extend Direction { … }` funciona (`tests/enums/*` usam enum com extend? **UNVERIFIED** em `tests/methods`) |
| 30 | Enums recursivos | **parcial** | exige indireção (design); só falha em backend (E0701/E0801) |
| 31–32 | Modelo de exaustividade / diagnósticos de inalcançável | adotada→E0311/E4602 | OK p/ enum; literais/ranges de inteiro ausentes |
| 33–34 | Gramática e representação sugeridas | impl livre | sem `TypedPattern` |
| 35 | Resumo normativo | parcial | regras de Pattern bindings e Match-expression não cumpridas |
| 36 | Direção do design | — | — |
| 37 | Alinhamento com extração condicional | adotada→P46 rev 13 | via `phase_46_union` |

Conflitos a registrar: (a) design §11/§29 usam arms-expressão e `match` como expressão — ausente; (b) §12/§13 (`let` em padrão) — código oposto; (c) §7/§26 discriminantes explícitos — sintaxe inexistente embora a spec §2 os cite; (d) §24–§25 `meta.enum_index` vs `variant_index_of`; (e) a spec não declara qual dos dois designs prevalece para §11–§13.
