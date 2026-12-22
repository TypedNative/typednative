# Phase 03 — Type System — estado de implementação
> Spec: [`phase-03-type-system.md`](../plans/phase-03-type-system.md) · Revision 37 · Auditoria: [`docs/audit/phase-03.md`](../audit/phase-03.md) (2026-10-11)

## 1. Estado

Classe (do banner): Partial.

- **Rev 38 (2026-11-20, §5.9a implementada com a Phase 54 54-B1; §5.11 item 6 implementada em 2026-11-25; §5.10 e uma regra permanente):** §5.9a especifica a conversao `[T] -> Slice<T>` (loan no dono nomeado; temporario literal com escopo da instrucao/construcao composta; `move Slice<T>` de dono nomeado e E5410). §5.10 declara `string` texto UTF-8 por construcao e a regra de fronteira (corte/`as_bytes`-para-texto valida a fronteira de codepoint ou e `trusted`; decoders `io`/`encoding` validam e retornam `Result`; uma futura entrada C-string idem ou `trusted`; hoje `string` nao e valor C direto). §5.11 item 6 especifica a conversao anotada `let s: String = <string>` (copia unica via `String.with_capacity` + `push_bytes_unchecked`; so um temporario fresco e liberado; a fonte nomeada continua usavel). Implementado: §5.9a e a conversao anotada do §5.11 item 6 (`coerce_string_to_owned` no checker, chamada de `alloc.string.string_to_owned` no HIR; fixtures `tests/layers/string_to_owned_conversion.tn`, `string_to_owned_argument_e0301.tn`, `tests/no_gc/string_to_owned.tn`). Nao implementado: a liberacao de uma fonte temporaria fresca (template/`StringClone`) apos a copia; sob `--no-gc` ela segue E2005.

- **Rev 37 implementada (2026-11-21):** operadores inteiros (`+ - * / % & | ^ << >>`, `-` unario) na condicao de um `if` estatico; uma operacao que nao dobra (overflow do tipo, divisao por zero, shift fora da faixa) deixa um `if` de run-time sem diagnostico; `checked_folded_integer` passa a recusar um resultado fora da faixa do tipo do operando.
- **`if` estatico implementado (2026-11-21):** §5.12 para condicoes feitas de literais e `const` (`check/static_if.rs`, `CheckResult::static_ifs`, baixa so a arm escolhida); faltam fatos de alvo e propriedades de tipo como operandos, aritmetica e a condicao que depende de parametro de tipo.
- **Rev 36 implementada (2026-11-20):** `core.testing.assert`/`assert_eq` (grupos de overload) e o runtime `tn_assert_fail`; limites registrados: sem `<arquivo>:<linha>`, a mensagem vai para stdout, `assert_eq` nao imprime os operandos, `string` nao e `Equatable`.
- **Rev 36 (2026-11-20, especificada):** §5.13 especifica `assert`/`assert_eq` (tipagem, saida da falha, `tn_assert_fail`); nada implementado.

- Rev 33 (2026-11-14): **`loop` sai das formas de laço** (Phase 01 rev 20, decisão do dono): `while (true)` é o laço infinito e `loop { ... }` é erro de sintaxe. Nenhuma regra de checagem mudou - `break`/`continue` fora de laço continua **E0312**, e o corpo de `while`/`for` continua sendo conferido em um escopo novo.

Entregue (rev 22, S07 incremento 1): `string.len()`/`string.is_empty()` (intrínsecos, ambos backends), `==`/`!=` em `string` por comparação de bytes (helper de runtime em C e LLVM), `<`/`<=`/`>`/`>=` em `string` rejeitados com E0301; fixtures `tests/strings/string_*.tn`. Pendente: fatiamento e `as_bytes` continuam rejeitados; a conversão anotada para `String` e a regra de fronteira UTF-8 foram especificadas na rev 37 e a implementação está pendente (o `[T] -> Slice<T]` idem). Entregue anteriormente: interning de tipos, unificação, defaulting de literais, checagem de E0314 (literais e folding G17, 49 testes .tn), try/else (E0307/E0315-E0317), E0311 em enums, narrowing por `is`/`if let`, E0301-E0303/E0306/E0313; `??` coalescing (rev 20: `T? ?? T -> T`, `T? ?? T? -> T?`, sem truthiness, preguiçoso, fora dos sítios de widening da §5.9; E0301 para LHS não-opcional e RHS incompatível; o LHS é **consumido** como em `let x = lhs;` e o lowering é um `match` by-value, não um `if let` — o payload `some` é movido (`Rvalue::MovePayload`), uma projeção de campo é um partial move e um payload `Copy` continua cópia; a residual de `Copy`/E2510 da rev 19 não vale mais; rev 21: `??` sobre campo não-`Copy` segue o gate `--partial-moves` da fase 28 §5.2 — E0012 desligado / `MoveField` ligado —, um local inteiro não tem gate, e projeção aninhada/não-local é E2509).
Pendente/desvios: E0305, E0308, E0309, E0310 e E0312 nunca emitidos; comprimento de array ignorado em unify (A03-06); `unknown` converte a qualquer tipo sem `is` (A03-05); if/else com ramos de tipos diferentes, corpo sem retorno e break/continue fora de laço aceitos silenciosamente (A03-01..A03-04).
Banner (Partial) mantido; afirma E0311 como pendente, o que a auditoria aponta como stale (A03-14). Divergência DoD §9.2 (E0309) vs teste do repo (E0301) registrada em A03-11; spec vence.

- Rev 34 (2026-11-14): **especificado, não implementado** - §5.12, o `if` estático: condição constante (literais, `const`, valores conhecidos do compilador, fatos do alvo) verifica os **dois** braços e baixa só o escolhido; um símbolo usado apenas no outro braço não é referenciado. `when` inalterado.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-01 | Forma-fonte aceita sem diagnóstico e sem lowering | A03-01, A03-02, A03-03, A03-04, A03-06, A03-05 |
| — | sem causa-raiz atribuida | A03-20, A03-07, A03-08, A03-09, A03-10, A03-15, A03-16, A03-17, A03-19, A03-21, A03-18, A03-11, A03-12, A03-14, A03-22, A03-13 |

<!-- rc:end -->

Contagem de veredictos (do §1 da auditoria, 40 regras): STALE=1, OK=15, DEVIATES=5, PARTIAL=10, MISSING=6, UNVERIFIED=2, ?=1.

### Banner: afirmações verificadas (§3 da auditoria)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial" | verdadeira, subestima | 5 códigos nunca emitidos + lacunas silenciosas (§6) |
| G17 literal/folded range audit complete (literais diretos/contextuais, agregados, locais static, genéricos, evaluator, nested > u64, meta compound/arg, substituições genéricas) | verdadeira | 49 `.tn` de E0314 em `tests/typecheck`+`tests/meta`; 3 sítios em `check.rs` |
| "Remaining: E0311 exhaustiveness … deferred to 24/27/46" | falsa/STALE | `check.rs` emite E0311 (6 `.tn`: p.ex. `tests/enums/*`; sonda u8) |
| "interface bounds" diferido | não verificado nesta fase (phase 24) | |
| "wide-integer `print` closed (G18, phase-07 rev 5 / phase-08 rev 6)" | verdadeira quanto às revisões: phase-07 Revision 5 e phase-08 Revision 6 citam G18 | cabeçalhos dos plans |
| rev 14 `try … else` substitui `?` | verdadeira | E0307/E0315–E0317 |
| rev 2 `??` Optional coalescing, `.Variant`, `match` expr | `??` verdadeira desde a rev 19 e com posse corrigida na rev 20 (implementado; A01-06 corrigido — o achado de 2026-10-11 registrava o token ausente), `.Variant` verdadeira (sonda g2), `match` expr **falsa** (não parseia em posição de valor, ver phase-01 sondas p1–p3) |

### Gaps (docs/ledger/GAPS.md)

| ID | Fase | Severidade | Classe | Descrição | Regra(s) | Dono |
|---|---|---|---|---|---|---|
| A03-01 | 03 | alta | impl-defect | `break`/`continue` fora de laço aceitos; E0312 nunca emitido | P03.5.5c | ty (ou hir/cfg E0503) |
| A03-02 | 03 | alta | impl-defect | Atribuição a alvo inválido/imutável (`1 = 2`, `f() = 3`, `a+1 = 3`, `read` param) aceita; E0305 nunca emitido; MIR descarta/aceita | P03.5.5b | ty |
| A03-03 | 03 | alta | impl-defect | Função `: i32` sem retorno / expressão final de tipo errado aceitas (`f(): i32 { }`, `{ "a" }`, `if` sem `else` com retorno só no ramo) | P03.5.4k | ty/cfg |
| A03-04 | 03 | alta | impl-defect | `if … else …` com ramos de tipos diferentes e `if` sem `else` como valor aceitos | P03.5.4i | ty |
| A03-06 | 03 | alta | impl-defect | Comprimento de array ignorado em `unify` (`[i32;3]` ≡ `[i32;4]`) | P03.3.3 | ty/cx |
| A03-05 | 03 | alta | spec-defect | `unknown` convertível a qualquer tipo sem `is` | P03.5.7 | ty/cx |
| A03-07 | 03 | média | impl-defect | `-true`, `-"a"`, `~"a"`, `~1.5`, `true + false` aceitos | P03.5.4a/b | ty |
| A03-08 | 03 | média | impl-defect | `Range` com bounds não numéricos aceito; E0310 nunca emitido | P03.5.4l | ty |
| A03-09 | 03 | média | impl-defect | `x is T` com `x` não-unknown/enum/optional aceito | P03.5.4g | ty |
| A03-10 | 03 | média | impl-defect | `for j of 5` aceito | P03.5.9 | ty |
| A03-11 | 03 | média | spec-defect | E0309/E0308 nunca emitidos; DoD §9.2 desmente testes | P03.5.6 | spec 03 |
| A03-12 | 03 | baixa | impl-defect | (**fechado**, A03-12) `let e = Err(2)`/`let o = none` sem anotacao deixavam `Infer` e passavam; agora sao **E0306** no binding, e a pos-condicao de §4 e verificada (`unbound_infers` + `debug_assert`) | P03.4.2 | ty |
| A03-14 | 03 | baixa | spec-defect | Banner stale (E0311) | — | docs |
| A03-13 | 03 | baixa | test-missing | E0304 sem `.tn`; narrowing sem compile-fail de reset | P03.5.4c, P03.5.7b | tests |

### Gaps candidatos (§6 da auditoria)

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| `break`/`continue` fora de laço aceitos; E0312 nunca emitido | impl-defect | P03.5.5c | alta | ty (ou hir/cfg E0503) |
| Atribuição a alvo inválido/imutável (`1 = 2`, `f() = 3`, `a+1 = 3`, `read` param) aceita; E0305 nunca emitido; MIR descarta/aceita | impl-defect | P03.5.5b | alta | ty |
| Função `: i32` sem retorno / expressão final de tipo errado aceitas (`f(): i32 { }`, `{ "a" }`, `if` sem `else` com retorno só no ramo) | impl-defect | P03.5.4k | alta | ty/cfg |
| `if … else …` com ramos de tipos diferentes e `if` sem `else` como valor aceitos | impl-defect | P03.5.4i | alta | ty |
| `unknown` convertível a qualquer tipo sem `is` | impl-defect (spec-defect parcial) | P03.5.7 | alta | ty/cx |
| Comprimento de array ignorado em `unify` (`[i32;3]` ≡ `[i32;4]`) | impl-defect | P03.3.3 | alta | ty/cx |
| `-true`, `-"a"`, `~"a"`, `~1.5`, `true + false` aceitos | impl-defect | P03.5.4a/b | média | ty |
| `Range` com bounds não numéricos aceito; E0310 nunca emitido | impl-defect | P03.5.4l | média | ty |
| `x is T` com `x` não-unknown/enum/optional aceito | impl-defect | P03.5.4g | média | ty |
| `for j of 5` aceito | impl-defect | P03.5.9 | média | ty |
| E0309/E0308 nunca emitidos; DoD §9.2 desmente testes | spec-defect | P03.5.6 | média | spec 03 |
| `Err(2)` sem T aceito sem E0306 | impl-defect | P03.4.2 | baixa | ty |
| E0304 sem `.tn`; narrowing sem compile-fail de reset | test-missing | P03.5.4c, P03.5.7b | baixa | tests |
| Banner stale (E0311) | spec-defect | — | baixa | docs |

## 3. Regras (tabela)

| ID | Veredicto | Código | Teste | Nota |
|---|---|---|---|---|
| P03.3.1 | STALE | `ty/src/kind.rs:125 TyKind` tem +Class, Vector, Matrix, Simd, Mask, Ptr, NonNull, Pinned, AlignedPtr, RangeFrom/To/Full, TypeSet, PackTuple… | — | esboço da fase 3 |
| P03.3.2 | OK | `ty/src/cx.rs:mk` (interner) | — | sem teste unitário dedicado localizado (UNTESTED p/ "interning identity") |
| P03.3.3 | DEVIATES | `cx.rs:unify`: `(Array(x,_),Array(y,_)) => self.unify(x,y)` ignora comprimento | — | sonda y1: `let b: [i32; 4] = a` (a: `[i32;3]`) → **0 diagnósticos** (alta) |
| P03.4.1 | DEVIATES | `check.rs` (CheckResult com dezenas de tabelas) | — | contrato real maior |
| P03.4.2 | OK | `unbound_infers` + `debug_assert` no `finish`; `let` sem anotacao com tipo aberto e E0306 (`Err(2)`, `none`) | `no_inference_variable_survives_a_successful_check`, `an_open_binding_is_e0306` |
| P03.5.2 | PARTIAL | `cx.rs:unify`/`bind_var`; Never/Error/**Unknown** unificam com tudo | — | `Unknown` unifica com qualquer tipo (ver P03.5.7) |
| P03.5.3a | OK | `cx.rs` int_vars/float_vars; sonda z8 | — | — |
| P03.5.3b | OK | `check.rs:7452,9102,9257` | `tests/typecheck/integer_literal_*.tn` (9) | — |
| P03.5.3c | OK | — | `tests/typecheck/integer_folded_{const,global,static}_overflow.tn` | — |
| P03.5.3d | OK | — | `integer_folded_{i64,u64}_evaluator_overflow.tn`, `…negation_evaluator_overflow.tn` | — |
| P03.5.3e | OK | — | `integer_nested_literal_above_u64_{const,global,static}.tn` | — |
| P03.5.3f | OK | — | `tests/meta/meta_compound_*`, `meta_argument_*` (≈14) | — |
| P03.5.3g | OK | `integer_folded_{struct_field,tuple_element,slice_element,aggregate_boundaries}…` | — | E4502 emissão não verificada aqui (fase 45) |
| P03.5.3h | OK | sondas x1,x3,u9: `i32`→`i64`, `u8 = i32`, `x + 1.5` → E0301 | `tests/typecheck/type_mismatch.tn` | — |
| P03.5.4a | PARTIAL | sonda x1: `"a"+1`, `"a"<1`, `i32+f64` rejeitados; **`true + false` aceito** | — | operadores aritméticos sobre `bool` não rejeitados |
| P03.5.4b | PARTIAL | sondas v5,x2: `-true`, `-"a"`, `~"a"`, `~1.5` → **0 diagnósticos**; `!1` → E0301 | — | só `!` é checado |
| P03.5.4c | OK | `check.rs` E0303 (18 sítios) E0304 (1); sondas u6,u7,k8 | E0303: 3 `.tn`; **E0304: 0 `.tn`** | E0304 UNTESTED em `.tn` |
| P03.5.4d | OK | `check.rs:11609,13537` | `tests/typecheck/unknown_field.tn` | spec §7 diz E0302 para "unknown field"; impl usa E0206 (fase 2 §7) |
| P03.5.4e | OK | sonda v4 → E0302 "not a valid index" | — | — |
| P03.5.4f | OK | sonda s1 E0303 | `tests/typecheck/struct_literal_{duplicate,missing,unknown}_field.tn` | duplicado usa E0303 (código "wrong # args") |
| P03.5.4g | MISSING | sondas v6,y7: `1 is string`, `x is i32` (x: i32) → 0 diagnósticos | — | forma aceita silenciosamente |
| P03.5.4h | OK | `check.rs` E0307 (29), E0316 (1), E0317 (1) | `tests/typecheck/try_non_result.tn`, `tests/optional/try_else_bind_optional.tn`, `tests/result/try_else_incompatible.tn`, `try_else_missing.tn` (parser) | — |
| P03.5.4i | MISSING | sondas z2 `if (true){1} else {"a"}` e k5 `if (true){1}` (sem else) usados como valor → 0 diagnósticos | — | **aceito silenciosamente** (alta) |
| P03.5.4j | OK | sondas z4, k6; v3 `return; ` em i32 → E0301 | — | — |
| P03.5.4k | MISSING | sonda k3 `function f(): i32 { "a" }` → 0 diagnósticos; v2 `function main(): i32 { if(..){return 1; } }` → 0; a9 `function f(): i32 { }` → 0 | — | tipo da expressão final e "queda sem return" ignorados (alta); MIR devolve valor indefinido |
| P03.5.4l | MISSING | sonda u4: `"a".."b"`, `1.5..2.5`, `true..false` → 0 diagnósticos; E0310 nunca emitido | — | — |
| P03.5.4m | UNVERIFIED | fase 17 | — | — |
| P03.5.5a | PARTIAL | sonda c1 → E0306 | — | spec diz "require init" (sem init e sem tipo = E0306) ok |
| P03.5.5b | MISSING | `rg "E0305"` em crates: 0 emissões; sondas u1 `p = 2`, u2 `p.x = 2` (param `read`), v1 `5 = x`, a3/a4/b1/d4 → 0 diagnósticos; MIR `--emit-mir u1` mostra `%0 = 2` | — | E1001 (`analyses/src/mir_access.rs:827-850`) cobre `read_locals`, mas não dispara em params `read` (sondas) |
| P03.5.5c | MISSING | `rg "E0312"`: 0 emissões; sonda a1/a2 aceita; `--emit-mir a1` produz só `return` | — | fase 05 spec §? atribui E0503 ("normalmente E0312"): ver `phase-05.md`; nenhum dos dois emitido na prática |
| P03.5.6 | DEVIATES | `rg "E0309"`: 0 emissões; sondas e3,u5 → **E0301** | `tests/typecheck/non_bool_condition.tn` espera E0301 | DoD §9.2 (E0309) desmentido por teste do próprio repo |
| P03.5.7 | DEVIATES | `cx.rs:unify`: `(Unknown,_) | — | (_,Unknown) => true`; sonda z1 `function g(u: unknown) { let n: i32 = u; }` → 0 diagnósticos / `unknown` converte para qualquer tipo sem estreitamento (alta, unsound) |
| P03.5.7b | PARTIAL | `check.rs:narrowing_from_cond` (5507) | `tests/typecheck/narrowing.tn` (run-pass) | sem compile-fail provando reset-on-write; sonda y7 prova estreitamento só p/ `i32` trivial |
| P03.5.8 | PARTIAL | sonda u3 `if let (a,b) = 5` → E3901 (código fora da faixa); E0308 nunca emitido; sonda e1 `if let Some(v) = 5` aceito (ver phase-01) | — | códigos diferentes do spec |
| P03.5.8b | DEVIATES (intencional) | sonda k4 aceita `while let x = n`; commit 9535fd3 "bare conditional binding over non-optional is irrefutable" | — | spec silenciosa; decisão não registrada em §11/§12 |
| P03.5.9 | PARTIAL | `check.rs` emite E2401 (k2) mas **`for j of 5`** (k1) aceito sem diagnóstico | — | inteiro como iterável aceito |
| P03.6.* | PARTIAL | ver acima (2: sondas; 3: ok; 5: DEVIATES via E0301 | 6/7: narrowing UNTESTED) | — |
| P03.7.* | ? | | P03.7.* | E0301–E0317 | §7 | ver §2 | | | | — | — |
| P03.8.* | PARTIAL | ver §2 | — | E0305, E0308–E0310, E0312 inexistentes |
| P03.9.5 | UNVERIFIED | sem dump | — | — |

## 4. Diagnósticos (tabela)

| Código | Spec (§) | Emitido em | Teste (.tn) | Veredicto |
|---|---|---|---|---|
| E0301 | §7 mismatch | `ty/src/check.rs` (≈20 sítios), `mir/src/lower.rs` | 19 `.tn` (`typecheck/type_mismatch.tn`, `non_bool_condition.tn`) | OK; também cobre "não-bool" (usurpa E0309) |
| E0302 | §7 "unknown field type/field" | `check.rs` (25 sítios) | 10 | DEVIATES de significado: impl = "campo em não-struct / índice inválido"; "unknown field" = E0206 |
| E0303 | §7 aridade | `check.rs` (18) | 3 | OK; também reusado para campo duplicado em struct literal |
| E0304 | §7 não chamável | `check.rs` (1) | 0 | UNTESTED |
| E0305 | §7 atribuição a imutável | **nunca** | 0 | MISSING |
| E0306 | §7 não infere | `check.rs` (4) | 1 | OK |
| E0307 | §7 `try` em alvo errado | `check.rs` (29) | 6 | OK |
| E0308 | §7 padrão/scrutinee | **nunca** (impl usa E3901 etc.) | 0 | MISSING |
| E0309 | §7 cond não-bool | **nunca** | 0 | MISSING (substituído por E0301) |
| E0310 | §7 range inválido | **nunca** | 0 | MISSING |
| E0311 | §7 não exaustivo | `check.rs` (1 sítio, enums) | 6 | OK parcial; banner diz diferido (STALE) |
| E0312 | §7 break fora de laço | **nunca** | 0 | MISSING |
| E0313 | §7 sem forma textual | `check.rs` (4) | 2 (`interpolate_*`) | OK |
| E0314 | §7 literal/folded fora de faixa | `check.rs:7452,9102,9257` | 49 | OK |
| E0315 | §7 `try` sem else | `parser/src/expr.rs:617`, `lib.rs:667` | 1 | DEVIATES de dono (parser, spec diz fase 3 §5.4) |
| E0316 | §7 | `check.rs` (1) | 1 | OK |
| E0317 | §7 | `check.rs` (1) | 1 | OK |
| E3901, E2401, E5404, E4924 | — | `check.rs` | vários | órfãos desta spec (outras fases) |

## 5. Mapa de implementação (informativo)

Código verificado e testes (cabeçalho da auditoria):

- spec: `docs/plans/phase-03-type-system.md`, Revision 18 (frozen).
- banner (1ª frase): "Partial — G17's integer-literal/folded-storage range audit is complete: direct and contextual literals, folded scalar and aggregate storage … Remaining: the cross-phase pattern/interface items already deferred to Phases 24/27/46 (E0311 exhaustiveness, interface bounds)."
- designs: `docs/DESIGN.md` §tipos/nulidade (`design-design-md.md`), `docs/design/design-alignment.md` (`??`, `.Variant`, `match` expr).
- código verificado: `crates/ty/src/{kind,cx,tables,check,const_,const_generic,meta,layout,abi}.rs` (23.5k linhas; `check.rs` 17.9k, 89 `#[test]`).
- testes: `tests/typecheck` (55 `.tn`: 49 sobre E0314/folding), `tests/result`, `tests/optional`, `tests/enums`, `tests/meta` (≈15 E0314), unit em `ty/src/check.rs`.
- método: leitura + sondas com `target/debug/tn.exe check` (sem cargo), scratchpad; sondas citadas por rótulo.

Dados de conversão (§7 da auditoria):

- Para `docs/status/phase-03.md`: linhas 3–34 (histórico rev 2–14, mover para CHANGELOG), 36–44 (banner), §5.3 bullets rev 6–13 (G17) como regra normativa compacta + tabela de testes; §9 DoD (estado).
- Mapa por regra não-OK: unify → `ty/src/cx.rs:unify` (Array: comparar `Const`; Unknown: restringir), checagem de blocos/if → `ty/src/check.rs` (`check_block`/`check_if`; expressão final vs `ret`), laços → contexto de laço no `check.rs` (flag/pilha) p/ E0312, atribuição → ramo `ExprKind::Assign` em `check.rs` (validar place + mutabilidade → E0305), unários/binários → `check_unary/check_binary`, range → ramo `ExprKind::Range` (E0310).
- Exemplo trabalhado: `tests/typecheck/narrowing.tn` (`unknown` + `is`, `T?` + `if let`).
- Incógnitas: onde exatamente `check.rs` trata cada ramo (arquivo de 18k linhas; requer spike de localização); regra desejada para `Unknown` (gradual vs. só via `is`).

## 6. Incrementos

Fase sem incrementos I1…In declarados na spec.

## 7. Movido da spec

Texto movido verbatim, na ordem original.

<a id="mov-1"></a>

### M1 — Cabeçalho: banner "Implementation status"

```text
> **Implementation status:** Partial — G17's integer-literal/folded-storage
> range audit is complete: direct and contextual literals, folded scalar and
> aggregate storage (nested leaves, local statics, annotated generic-struct
> globals), evaluator-width arithmetic, nested oversized literals, signedness
> of meta arguments and compound assignments, and numeric generic
> substitutions. Remaining: the cross-phase pattern/interface items already
> deferred to Phases 24/27/46 (E0311 exhaustiveness, interface bounds). The
> rev-13 G17 deferral of wide-integer `print` to Phase 07/08 is closed (G18,
> phase-07 rev 5 / phase-08 rev 6).
```

## 8. Histórico de revisões

```text
> **Revision:** 21 (frozen) — rev 21 makes `??` on a non-`Copy` field follow
> the `--partial-moves` gate of phase 28 §5.2 (rev 11): a local `lhs` is a
> whole-local move with no gate, a non-`Copy` field is **E0012** off /
> `Rvalue::MoveField` on, a `Copy` field stays a copy, and a nested/non-local
> projection stays the **E2509** boundary (accepted narrowing). The design §14
> example `user.nickname ?? "Anonymous"` therefore requires `--partial-moves`
> or `clone`. `??` adds no gate of its own. Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 20 (frozen) — rev 20 makes `??` **consume** its left operand
> (exactly like `let x = lhs;`) and lower it as a by-value `match`
> (`some(v) => v` / `none => rhs`), not an `if let`: `if let` borrows its
> scrutinee, `??` consumes it. The `some` payload is moved out
> (`Rvalue::MovePayload`), a field projection is a partial move, and a `Copy`
> payload stays a copy; the rev-19 `Copy`-only/**E2510** residual is removed.
> Laziness, right-associativity, precedence and the two **E0301** errors are
> unchanged. Recorded in `docs/plans/CHANGELOG.md`.
> **Revision:** 19 (frozen) — rev 19 specifies `??` coalescing: the left
> operand must be `Optional(T)`, the result is `T` for a `T` right operand and
> `T?` for a `T?` right operand, there is no truthiness, evaluation is lazy,
> and `??` is not a §5.9 widening site. A non-optional left operand and a
> mismatched right operand are **E0301** (no new code). Recorded in
> `docs/plans/CHANGELOG.md`.
> **Revision:** 14 (frozen) — rev 14 replaces postfix expression `?` propagation
> with required extraction `try expression else …` (§5.4; the `T?` optional type
> is retained; E0307 reworded and E0315–E0317 added; error composition via the
> Phase 48 `Result.map_error` generic extension). rev 13 closes G17: the constant evaluator folds
> against the destination/contextual integer type (contextual unsigned
> arithmetic, source-signedness of folded scalar storage including nested
> aggregate leaves and generic-struct globals, and numeric generic
> substitutions), rejecting out-of-range values as E0314 instead of truncating
> or wrapping. rev 12 checks folded integer arguments from
> expressions and references against `meta function` parameter types before
> execution. rev 11 checks direct integer-literal arguments to
> `meta function` calls against their declared parameter types before folding.
> rev 10 applies folded integer range checking to
> `meta function` compound assignments, retaining signed/unsigned type and
> aborting overflow. rev 9 reports E0314 for nested folded-initializer
> literals whose magnitude exceeds `u64::MAX`. rev 8 reports E0314 for folded integer arithmetic
> exceeding the evaluator's signed or unsigned 64-bit representation. rev 7 checks integer leaves of structurally
> matching folded program-storage aggregates against their destination
> field/element types; out-of-range leaves report E0314. rev 6 extends **E0314** to compile-time folded
> `const`, global, and local-static integer initializers whose value does not
> fit the declared integer type (G17). rev 5 rewords **E0313**: a concrete composite
> (struct, tuple, fixed array, slice) whose components all have a textual
> form interpolates normally (Phase 7 §4.8/Phase 8 §5.10); the diagnostic
> remains for values with a non-stringable component and for unconstrained
> generic parameters at the template definition. rev 4 adds contextual integer-literal range
> validation and **E0314**. rev 3 adds **E0313**: interpolating a composite
> value was rejected outright (no defined textual form; made the Phase 7/8 limitation
> explicit instead of emitting invalid codegen). rev 2 adds the 2026-09-17 surface: `??` Optional
> coalescing (lazy, no truthiness), contextual enum variant inference
> (`.Variant` against an expected type; error without one), full-pattern `for`
> bindings, and `match` as an expression (guards, `else`, `|` or-patterns).
> `where T.<Property>`/`when` structural reasoning is Phase 35/42.
```
