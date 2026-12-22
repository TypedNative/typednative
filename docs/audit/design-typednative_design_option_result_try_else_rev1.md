# Auditoria de design — `typednative_design_option_result_try_else_rev1.md` (Option, Result & `try … else`)

Design: Draft Rev 1, 35 seções. Specs destino: `docs/plans/phase-03-type-system.md` §5.4 (`TryElse`), §7 (E0307/E0315/E0316/E0317), `docs/plans/phase-01-lexer-parser-ast.md` (rev 3, `try … else`, remoção de `?`), `docs/plans/phase-46-patterns-enums.md` §1 nota rev 17 e §12.2. Evidência de código: `crates/parser`, `crates/ty/src/check.rs` (E0307/E0315–E0317), `crates/ty/src/check.rs:6077` (sugestão `Result.map_error`), `tests/optional/try_else_*.tn`, `tests/result/try_else_*.tn`, `tests/result/try_operator.tn`.

| § / decisão do design | Destino | Evidência | Observação / conflito |
|---|---|---|---|
| §3 / freeze 1–2: spelling `Option<T>`; `T?` removido/rejeitado | **não adotada** | spec 03 §5.4 e todo `tests/optional/*.tn` usam `T?` (`x: i32?`, `H?`); nenhum teste usa `Option<…>` | **conflito direto**: o design diz que `T?` é rejeitado; spec 03/46 e código tratam `T?` como a forma nativa. Nenhuma spec registra a decisão de recusa |
| §3 / freeze 3: `maybe T` não existe | adotada (por omissão) | sem keyword `maybe` | — |
| §4 / freeze 4–6: `none`; lift implícito `T → Option<T>`; `Some(...)` não obrigatório | adotada→phase-03 §5.3/§5.4 | `tests/optional/iflet_some.tn` (`return u` com retorno `User?`), `none.tn` | forma de padrão é `some(x)` (minúscula) em match; design não a define |
| §5 / freeze 7–8: `Option` sem razão; `Result` quando razão importa | adotada (princípio) | — | sem regra verificável |
| §6: `Result<T,E>` biblioteca ou compilador | **aberta** (§33) | `PatKind::Result`, `VariantRef::ResultOk` fixos no compilador (`ast/node.rs`) | Fase 46 §5.9 "Result migration" não feita; código assume "compilador" |
| §7: `if (let …)` com `Option`/`Result`; `match` com `.Ok(let config)` | parcialmente adotada→phase-46 | `tests/enums/paren_iflet_optional.tn`, `tests/result/result_iflet.tn`; **`let` dentro do padrão não é parseado** (`parser/src/pat_ty.rs`) | design usa `.Ok(let config)`; código aceita `Ok(config)`/`.Variant(x)` sem `let` — ver phase-46 P46.2.u13 |
| §8 / freeze 10–11: `try expr else …`; `else` obrigatório | adotada→phase-03 §5.4, phase-01 | `tests/result/try_else_missing.tn` (E0315) | — |
| §9 / freeze 12: `try Option<T>` produz `T` / executa `else` | adotada | `tests/optional/try_else_fallback.tn`, `try_else_return.tn` | — |
| §10 / freeze 13–14: `try Result` ; `else (let error)` liga `E` direto | adotada | `tests/result/try_else_bind.tn`, `try_else_binding_scoped.tn` (E0201) | — |
| §11 / freeze 15: `else (let error)` em Option rejeitado | adotada | `check.rs` E0316; `tests/optional/try_else_bind_optional.tn` | — |
| §12–§14 / freeze 16–18: `else return` propaga `none`/`.Err` | adotada | `tests/result/try_operator.tn`, `tests/optional/try_else_return.tn`, `try_else_return_non_optional.tn` | — |
| §15 / freeze 19: transformação de erro explícita | adotada→phase-03 + phase-48 §5.12 | `tests/result/try_else_incompatible.tn` (E0317 com sugestão `Result.map_error`), `tests/methods/result_map_error*.tn` | — |
| §16 / freeze 22: `try … else` como expressão com fallback | adotada | `tests/optional/try_else_fallback.tn` | `else` divergente tem tipo `Never` (spec 03 §5.4) |
| §17 / freeze 20–21: `if let` condicional vs `try` obrigatório | adotada→phase-46 §1 nota rev 17 | spec 46 §1 | — |
| §22: sem `?` pós-fixo | adotada→phase-01 rev 3 | `tests/result/try_operator.tn` (comentário "removed postfix `?`") | não encontrei teste compile-fail que prove a rejeição de `x?`: UNTESTED |
| §23 / freeze 2: sem `T?` | **não adotada** | idem §3 | conflito (acima) |
| §25 / freeze 23: sem semântica de exceção | adotada | por construção | — |
| §26–§27 / freeze 24: alvos built-in só Option/Result; enum arbitrário não | adotada→phase-03 (E0307) | `check.rs` E0307; spec 46 §12.2 fechada rev 17 | teste `E0307` para enum arbitrário não localizado nesta auditoria: UNVERIFIED |
| §28–§29 / freeze 25: ownership/drop corretos na extração | adotada (princípio) | nenhum teste `NeedsDrop` em `tests/optional`/`tests/result` | UNTESTED (design §34 lista "residual payload moved … not dropped twice") |
| §30: `try await …` precedência | **aberta** | `tests/parallel/async_await.tn` não combina com `try` | — |
| §31: diagnósticos (mensagens) | adotada em substância | E0315/E0316/E0317 | texto exato não verificado |
| §33: decisões abertas (Option nativo vs lib; protocolo de resíduo; sintaxe de extração emprestada; lints) | aberta | spec 46 §12.2/§12.6 fecham/adiam | spec 46 rev 17 fechou "protocolo geral" como não-objetivo |
| §34: testes requeridos | parcial | cobertos: lift, none, if-let, try Option/Result, else (let error), propagação, incompatibilidade, mapeamento explícito, fallback, sem-else; **faltam**: ownership/drop (4 itens) | G-test: `tests/optional`/`tests/result` sem fixtures de drop |

## Conflitos e lacunas a registrar

1. **`Option<T>` vs `T?`** (alta relevância documental): design Rev 1 rejeita `T?`; spec 03/46 e 100% dos testes usam `T?`. Decisão não registrada em nenhuma spec; precisa de CHANGELOG ou nota "superada".
2. Padrões com `let` (design §7, §10) não implementados (ver phase-46).
3. §28–§29 sem fixtures de drop.
