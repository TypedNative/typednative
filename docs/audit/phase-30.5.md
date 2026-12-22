# Auditoria — Phase 30.5 Lexer: the `@` attribute token

## 0. Cabeçalho
- spec: `docs/plans/phase-30.5-lexer-at-token.md`, Revision 1 (frozen). Banner: "Done — `@` now lexes as `Punct::At` (spelling `"@"`) with a unit test; no parser/AST changes yet (Phase 32 consumes the token)."
- designs: nenhum dedicado (atributos em `native-vector-matrix-simd.md` §§25-27, tratados na Fase 32).
- código verificado: `crates/lexer/src/cursor.rs:199` (variante `Punct::At`), `:253` (`as_str`), `:1019` (`b'@' => Some(Punct::At)` na camada de 1 caractere de `lex_punct`; push L1022-1025), `crates/lexer/src/cursor.rs:535` (E0001 para caractere inesperado), `crates/parser/src/{item.rs:44,125,387,839; stmt.rs:137}` (consumo do token).
- testes: `crates/lexer/src/lib.rs:62-71 at_token` (1 teste Rust). Nenhum `.tn` dedicado em `tests/lexer/` para `@` token puro.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P30.5.2.1 | Nova variante `Punct::At` | §2/§3 | OK | `cursor.rs:199`; `lib.rs:64 at_token` | |
| P30.5.2.2 | `@` → exatamente um `Punct(At)` com span exato | §2/§4 | OK | `cursor.rs:1019-1025`; `the_lexer` test `at_token_span_is_one_byte` afirma o span byte a byte (`@align` → 0..1; `  @ @` → 2..3 e 4..5) | cobertura verificada em 2026-11-01 |
| P30.5.2.3 | `Punct::as_str(At) == "@"` | §2/§3 | OK | `cursor.rs:253`; `lib.rs:69` | |
| P30.5.4.1 | Sem `E0001` para `@` | §4/§7 | OK | `lib.rs:70 assert!(lex_text("@").errors.is_empty())` | |
| P30.5.4.2 | `"@@"` ⇒ `At, At` | §4 | OK | `lib.rs:66-68` (`@ @align @@`) | |
| P30.5.4.3 | Longest-match dos demais puncts inalterado | §4/§6.1 | UNTESTED | `cursor.rs:~990-1020` (1 char é a última camada); sem teste específico de regressão | Mantido por construção |
| P30.5.5.4 | Arquivo com `@` falha no parser com `E0002` | §5.4/§8 manual | STALE | `parser/src/item.rs:44 if self.at_punct(Punct::At)` — o parser agora **consome** atributos | Transição declarada na spec já terminou |
| P30.5.6.3 | Nenhum programa existente muda de tokens | §6.3 | UNVERIFIED | não varri `tests/**/*.tn` por `@` fora de `//@`; hoje há uso legítimo (`@align`, `@repr`) | Invariante de momento histórico |
| P30.5.9.2 | Teste unitário passa; suíte verde | §9 | UNVERIFIED | teste existe; execução fora do escopo | |

## 2. Diagnósticos

| Código | Declarado | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0001 (comportamento removido p/ `@`) | §7 | `cursor.rs:535` (outros caracteres) | `lexer/src/lib.rs:199` p/ outro char | OK |
| E0002 (transitório p/ `@`) | §5.4 | — (já não aplicável a `@` válido) | — | STALE |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "`@` now lexes as `Punct::At` (spelling `"@"`)" | verdadeira | `cursor.rs:199,253,1019` |
| "with a unit test" | verdadeira | `lexer/src/lib.rs:62` |
| "no parser/AST changes yet (Phase 32 consumes the token)" | **falsa/STALE** | `parser/src/item.rs:44,125`, `stmt.rs:137` parseiam atributos; `ty/src/check.rs:4140` valida |

## 4. Design ↔ spec
- Sem conflito: o design usa `@name(args)`; a spec só reserva o token.
- Decisões abertas §12: "placement grammar" decidida na Fase 32 (parser aceita item, campo, local, parâmetro? confirmar em `item.rs:839` campo/variante e `stmt.rs:137` local); "`@` iniciar token multi-caractere" — nenhum (confirmado: `@` só em `cursor.rs:1019`).
- Possível interação não coberta: `@` dentro de literais de template (`` `...@...` ``) é texto de template, não passa por `lex_punct` (não verificado, UNVERIFIED).

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 2 | — |
| algoritmo | 2 | — |
| exemplo trabalhado | 1 | só tabela de testes |
| tabela de erros | 2 | — |
| interfaces | 2 | — |
| critérios | 2 | — |

## 6. Gaps candidatos
| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| Banner e §5.4/§8 "manual" desatualizados (parser já consome `@`) | spec-defect (STALE) | P30.5.5.4 | baixa | docs/plans |
| Teste de span do token `@` ausente | test-missing | P30.5.2.2 | baixa | lexer |
| Fase é lexer-only e já absorvida pela Fase 32: candidata a fusão/arquivamento no formato v2 | plan-defect | todas | baixa | docs/plans |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-30.5.md`: banner L4-5 e L5.4 (nota de estado transitório).
- Mapa de código: lexer `crates/lexer/src/cursor.rs` (`Punct::At`, `lex_punct`); parser consumo em `crates/parser/src/item.rs`. Nada a criar.
- Exemplo trabalhado: `"@align(16)"` → `[Punct(At), Ident(align), Punct(LParen), IntLit, Punct(RParen)]` — verificável por `lexer/src/lib.rs`.
- Incógnitas: nenhuma.
