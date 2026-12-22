# Auditoria de design — `typednative_phase_48b_generic_methods_generic_extensions.md` (Phase 48b: `extends` genérico; por que não unifica com `extend`)

Design: Draft Rev 1, addendum à Phase 48. **Nenhuma spec em `docs/plans/` adota este addendum** (o Feature Plan 48 o cita como "separate Phase 48b draft … outside this Plan"; `rg 48b docs/plans` só aparece no plano). Portanto todos os itens abaixo são "não promovida" até existir spec; o destino de código foi verificado diretamente.

| § | Decisão | Destino | Evidência / observação |
|---|---|---|---|
| 1–2 | Pergunta e distinção de topologia (`extends` fechado/único, `extend` aberto/plural) | **aberta** (nenhuma spec) | coerente com a spec 48 §6.6/§12.1, que já separa `extend`/`extends`/`implements` |
| 3 | Coerência sem regra órfã depende de `extend` sem autoridade estrutural | adotada→P48 §6.6/§12.1 (substância) | spec 48 §5.1.7 "extend never implies implements, alters layout, or creates a virtual slot" |
| 4 | Precedente Swift (justificativa) | — | informativo |
| 5 | Decisão: `extend` e `extends` seguem distintos | adotada de fato | parser mantém construtos separados |
| 6.1 | Parâmetros genéricos em `extends` (`class SortedList<T> extends List<T>`) | adotada parcialmente de fato | `ast::ClassDecl{generics, base}`; exemplo em `tests/layers/core_ops_class_generic_base.tn` (`class Mid<U> extends Base<U>`) |
| 6.1 | `where T.Implements(...)` em `class … extends` | **não implementada** | `ast::ClassDecl` não tem `where_clause` (`crates/ast/src/node.rs:649–662`); forma não aceita e sem diagnóstico dedicado — erro de sintaxe genérico (UNVERIFIED qual código) |
| 6.2 | Base const-genérico (`extends MatrixView<T, N, N>`, `where N > 0`) | **não verificada** | nenhum teste de classe com parâmetro const; `where` ausente (acima) |
| 6.3 | Restrições de `extends` são de boa-formação do tipo (erro de formação, não de candidatura) | **não implementada** | sem checagem de bound na formação `SortedList<Foo>`; bounds no cabeçalho `<T: I>` seguem o caminho de `where_clause`/bounds de generics — comportamento/diagnóstico não confirmado |
| 6.4 | Sem modelo de ambiguidade em `extends` | adotada por construção | `base: Option<TypeRef>` (um só) |
| 7 | Reuso do vocabulário da Fase 48 | adotada (superfície) | — |
| 8 | Coexistência `extends` + `extend<T> SortedList<T>` | adotada (spec 48 geral) | sem teste específico |
| 9 | Testes requeridos (7) | **ausentes** | nenhum dos 7 em `tests/classes` ou `tests/methods` |
| 10 | 7 decisões a congelar | **aberta** | sem fase que as congele; sem número de fase 48b em `docs/plans/README.md` |
| 11 | Não-objetivos | adotada (por omissão) | — |

Conclusões: (1) a decisão central (não unificar) já é verdadeira no código; (2) a feature de fato pedida ("generic extends" com `where` e erro de formação) **não existe** e não tem spec; (3) precisa de ou um registro "rejeitado/adiado" em `docs/plans/CHANGELOG.md`, ou uma spec Phase 48b com E-codes próprios — hoje nenhuma das duas existe.
