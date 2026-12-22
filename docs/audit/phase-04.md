# Auditoria — Phase 04 HIR

## 0. Cabeçalho

- spec: `docs/plans/phase-04-hir.md`, Revision 3 (frozen).
- banner: "Done — HIR desugar with structural invariants and typed non-`Infer` expressions landed (rev 3: slice-element store-back via `IndexSet` for G22)."
- designs: `docs/DESIGN.md` (pipeline), `docs/design/design-alignment.md` (`match`, `for`, `try … else`); design §53/§54.7–54.8 citados pela spec (não localizados nesta auditoria em `docs/design/`; UNVERIFIED).
- código verificado: `crates/hir/src/{lib,data,lower,report,escape}.rs` (8.5k linhas; `lower.rs` 5.8k), consumidor `crates/mir/src/lower.rs`.
- testes: unit em `hir/src/lib.rs` (5: `lowers_simple_function`, `lowers_for_of_to_loop`, `lowers_if_let_to_has_variant`, `lowers_while_let`, `lowers_template_to_format`); `.tn`: `tests/hir/desugar.tn` (1, **check-only**, sem oráculo), `tests/access/for_write_store_back.tn(+.expected)`, `tests/access/for_*`.
- método: leitura + sondas com `target/debug/tn.exe` (`--emit-hir`, `--emit-mir`, `run` com timeout).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P04.3.1 | Modelo `HirCrate{items,bodies}`, `Body{owner,params,locals,root:ExprId,types,narrow,captures}` | §3 | DEVIATES | `hir/src/data.rs:Hir{functions,closures,…}`, `Body{params,locals,stmts}`; `Expr` é enum recursivo sem `ExprId`; tipos ficam no próprio nó (`ty`) | spec descreve arena com ids; impl é árvore |
| P04.3.2 | `ExprKind` (Literal Local Binary Unary Call Field Index Tuple Array Struct EnumCtor ResultCtor Range Block If Try Is Access Closure) | §3 | STALE | `data.rs:Expr` (≈100 variantes: Format, HasVariant, ReadElement, IndexSet, EnvLoad/EnvStore, Atomic*, Math*, …) | esboço |
| P04.3.3 | `Stmt{Let,Assign,Drop,Expr}` | §3 | PARTIAL | `data.rs:Stmt` (Loop/If/Break/Continue/Return explícitos; `Drop` na MIR) | |
| P04.3.4 | `LocalDecl{id,name,ty,access,storage,mutable}` | §3 | PARTIAL | `data.rs:LocalDecl` | campo `mutable` ausente (E0305 nunca existiu; ver phase-03) |
| P04.3.5 | `Expr.ty` concreto, nenhum `Infer` | §3.1,§6.1,§9.4 | UNVERIFIED | sem validador: `rg "validate\|verify" crates/hir` → nenhum; `lower.rs` produz `Expr::Error(ty)` (linhas 2996,3145,3179,3204,3413,3808,4028,4057) | invariante enunciada, nunca verificada; banner "typed non-Infer landed" sem evidência |
| P04.4.1 | `lower(...) -> {hir, errors}` | §4 | OK | `hir::lower` devolve `Lowered { hir, errors }`; o driver emite os diagnósticos (E9000) e para antes das análises. `Lowered::into_hir` recusa (panica) um resultado com erros para os helpers de teste/análise (A04-06) | testes `lowering_reports_no_errors_for_a_checked_program`, `a_lowering_error_cannot_be_ignored` |
| P04.4.2 | Pós: sem Template/IfLet/WhileLet/ForOf/ForIn | §4,§6.2 | OK (por construção) | tipos de saída `data.rs:Expr/Stmt` não possuem essas variantes; `Format`, `HasVariant`, `Loop` | sem teste de invariante estrutural (spec §8) |
| P04.5.1 | Template → concat/`to_string` | §5.1 | DEVIATES | `lower.rs:3226` `Expr::Format{parts}`; teste `lowers_template_to_format` | forma diferente (nó dedicado); spec STALE |
| P04.5.2 | `?`/`Try` → match Ok/Err | §5.2 | STALE | spec descreve `?`; rev 14 da fase 3 removeu `?`. HIR: `data.rs:ElseResidual{Return,Bind,Fallback}`, `lower.rs:lower_else_residual` | `try … else` sem seção na spec 04; sem teste HIR dedicado |
| P04.5.3 | `if let`: scrutinee uma vez, vive até fim do ramo | §5.3,§6.3 | UNTESTED | `lower.rs` IfLet → `Expr::HasVariant`; `lowers_if_let_to_has_variant` (só forma) | invariante de tempo de vida: nenhum teste estrutural |
| P04.5.4 | `while let`: scrutinee por iteração; drop no fim | §5.4,§6.4 | UNTESTED | `lowers_while_let` (forma) | sem teste de drop/iteração |
| P04.5.5 | `for…of`: `index<len` + ReadElement; sem mover coleção | §5.5,§6.5 | PARTIAL | `lower.rs:~2330-2420` (loop While + `IndexSet`); `--emit-hir` de sonda fc | **`continue` pula o incremento** (ver §6) |
| P04.5.5b | Store-back de `for write` (rev 3) | §5.5 | OK | `lower.rs:2367-2395` (`store_back`), `tests/access/for_write_store_back.tn(+.expected)` | `break`/`continue` e `Range` com `for write`: gap reconhecido, sem diagnóstico (E1301 "should be") |
| P04.5.6 | `for…in`: valor = índice | §5.6 | OK | `lower.rs` `ForKind::In → local_expr(index_local)` | sem `.tn` com `.expected` localizado |
| P04.5.7 | Closures: item anônimo + capturas (ByCopy/ByMove/ByRead/ByWrite) | §5.7,§6.7 | PARTIAL | `data.rs:ClosureFn{captures: Vec<CaptureMeta>}`, `Expr::Closure{captures: Vec<CaptureUse>}` | classificação final é da fase 17; teste "capture list complete" (spec §8): não localizado |
| P04.5.8 | `read`/`write` de if-let/loops materializados como Access | §5.8 | PARTIAL | `data.rs:HirAccess`, `LocalDecl.access` | `Access` expr não existe como variante com esse nome |
| P04.6.6 | `Ok`/`Err` → `ResultCtor` | §6.6 | OK | `lower.rs` (variantes Result ctor) | sem teste HIR |
| P04.6.8 | Refinamento ≠ declaração de acesso | §6.8 | UNVERIFIED | | |
| P04.u.1 | Alvo de atribuição qualquer vira `Expr::Assign{target}` sem validação | (implícita §1: "nenhum construto-fonte sobrevive sem sentido") | MISSING | `lower.rs:3329-3412`: `other => Expr::Assign{target: other,…}`; sonda a3/a4 em phase-01; `--emit-mir u1` | sem diagnóstico (E0402 nunca existiu); MIR descarta alvos não-lugar |
| P04.u.2 | `break`/`continue` fora de laço | (§5.5 fase 3) | MISSING | `lower.rs:1621-1622` emite `Stmt::Break/Continue` sem contexto de laço; sonda a1: `--emit-mir` → apenas `return` | aceito silenciosamente |
| P04.u.3 | Expressoes de erro/forma nao lowerizada -> `Expr::Error` | — | OK | toda construcao passa por `Lowerer::error_expr`, que conta e faz `lower` devolver **E9000** (nao ha mais `Expr::Error(ty)` solto); o placeholder so existe junto de um diagnostico (A04-06) | `a_lowering_error_cannot_be_ignored` |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0401 | §7 "internal: unsupported pattern, irrefutability" | `ty/src/check.rs:6409` com **significado diferente** ("nested patterns in enum variants not supported") | `tests/enums/nested_pattern_rejected.tn` | DEVIATES; emitido pela fase 3, não pela HIR |
| E0402 | §7 "`?` lowering mismatch" | nunca | — | MISSING (obsoleto: `?` removido) |
| E9xxx (ICE) | §7 "internal errors E9xxx" | nunca (`rg E9000` = 0, ver phase-00) | — | MISSING |
| E2101 | — | `hir/src/escape.rs:942` ("region value escapes") | unit `escape.rs:1277` | órfão desta spec (fase 21) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "HIR desugar … landed" | verdadeira | `hir/src/lower.rs` |
| "with structural invariants" | **falsa** | nenhum validador/teste estrutural (spec §8/§9.2/§9.4); só 5 unit tests de forma |
| "typed non-`Infer` expressions landed" | não verificável / sem evidência | sem verificador; `Expr::Error(ty)` presente |
| "rev 3: slice-element store-back via `IndexSet` (G22)" | verdadeira | `lower.rs:2379-2395`; `tests/access/for_write_store_back.tn` |
| `match` como construto dedicado (rev 2: "HIR shape is a `Match`") | **falsa** | `data.rs:Expr/Stmt` sem variante `Match`; `lower.rs:lower_match`/`lower_match_arms` (1765/1800) geram cadeia de `If` + `HasVariant` (sequential checks, que a spec admite como "first lowering", mas a forma HIR prometida não existe) |
| "Done" | falsa | `continue` em `for…of` gera laço infinito (§6) |

## 4. Design ↔ spec

- Spec §5.2 ainda descreve `?`; fase 1/3 removeram `?` (rev 3/14). Falta a seção `try … else` (design-alignment).
- §5.1 (Template → concat) vs. código `Format`: o contrato com fases 7/8 (§4.8) vive nelas, não na 04.
- §5.5 nota `Range`+`for write` "should be E1301" — design pede erro; código aceita e descarta escritas (gap reconhecido, sem diagnóstico).
- OPEN §12 "for…of sobre tipos de usuário rejeitado aqui ou na fase 24": superado: `lower.rs:lower_for_protocol` implementa o protocolo `next()` (fase 50 §5.5); spec desatualizada.
- Frozen §11.6 ("closures capturadas estruturalmente, final na fase 17") consistente.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | esboço arena; real é enum-árvore com ~100 variantes |
| algoritmo por pass | 1 | desugarings dados; sem `match`, `try … else`, protocol-for, atribuição composta, índices |
| exemplo trabalhado | 1 | pseudo-código; sem fonte → `--emit-hir` real |
| tabela de erros | 0 | E0401/E0402 não correspondem ao código; E9xxx inexistente |
| interfaces | 1 | `lower` sem canal de erros no código |
| critérios de aceite | 1 | "validator" e "snapshot" sem artefato |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `continue` dentro de `for … of`/`for … in` pula `index = index + 1` → laço infinito (confirmado: `tn run` de `for x of xs { if (x==2) { continue; } print(x); }` trava; `--emit-hir` mostra `continue` antes do `assign`). Documentado como "pre-existing HIR defect" (`lower.rs:2377`, spec §5.5), **nenhum teste** usa `continue` (`rg '\bcontinue\b' tests` = 0) | impl-defect | P04.5.5 | alta (miscompila) | hir (`lower.rs:~2340-2420`) |
| `break`/`continue` fora de laço: HIR emite `Stmt::Break/Continue` sem contexto; MIR gera só `return` | impl-defect | P04.u.2 | alta | hir/ty/cfg |
| Alvo de atribuição inválido (`1 = 2`, `f() = 3`) passa por `Expr::Assign` sem diagnóstico e some na MIR | impl-defect | P04.u.1 | alta | hir/ty |
| `for write` sobre `Range`/após `break` descarta mutações; sem diagnóstico (E1301 prometido) | impl-defect | P04.5.5b | média | hir/access |
| Sem validador estrutural (`Expr.ty` nao-Infer, nos de superficie) nem snapshots; `tests/hir/desugar.tn` sem oraculo | impl-defect → **corrigido** | P04.9 | média | **corrigido 2026-11-02**: `crates/hir/src/surface.rs::check_expr` valida cada expressao **enquanto a arvore e construida** (`hir::lower::lower_expr` chama o validador em cada no e empurra os diagnosticos em `Lowered::errors`, que o pipeline ja reporta como **E9000**): (a) nenhum no de superficie `Expr::Error` sobrevive a um type check bem-sucedido, (b) `report::expr_type` nao pode ser uma variavel de inferencia (`TyKind::Infer`), e (c) um `Expr::Local` tem de nomear um local declarado no corpo. Testes unitarios negativos para os tres (mais o positivo) em `hir::surface::tests`, e o snapshot/determinismo do dump em `crates/driver/tests/hir_snapshot.rs` (`--emit-hir` byte-identico entre execucoes) |
| `lower` sem canal de erros / ICE; `Expr::Error` propagado silenciosamente | impl-defect | P04.4.1, P04.u.3 | média | hir |
| `if let`/`while let` temporários: invariantes sem teste | test-missing | P04.5.3/4 | baixa | hir |
| Spec: `?`, `Format`, protocolo `next`, E0401/E0402 stale | spec-defect | P04.5.2 | baixa | docs |

## 7. Dados de conversão v2

- Para `docs/status/phase-04.md`: linhas 3–12 (histórico rev 2/3), linha 15 (banner), §5.5 bullet "rev 3 (`for write` store-back)" parte de gap (linhas ~184–192), §9 DoD.
- Mapa por regra: for → `hir/src/lower.rs` (`lower_for_*`, ~2330–2440; latch/continue: criar bloco de incremento ou `Stmt::Continue` com salto ao latch; MIR `mir/src/lower.rs:1656-1662` consome `Break/Continue`); assign → `lower.rs:3329-3412`; validador novo `hir/src/validate.rs` (percorrer `Expr` e checar `ty` != Infer, existência de variantes proibidas); erros → mudar `lower` para devolver `Vec<Diagnostic>`.
- Exemplo trabalhado: `tests/hir/desugar.tn` com `--emit-hir` (saída real vista na sonda: `loop While / if / let read-element / assign`).
- Incógnitas: formato/estabilidade do dump (`report.rs:dump`) para snapshots; decisão sobre introduzir `Match` em HIR (Phase 42/S3 depende dela); design §53/§54.7 citados pela spec não existem em `docs/design/` com esse conteúdo (UNVERIFIED).
