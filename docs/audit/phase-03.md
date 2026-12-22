# Auditoria — Phase 03 Type System

## 0. Cabeçalho

- spec: `docs/plans/phase-03-type-system.md`, Revision 14 (frozen).
- banner (1ª frase): "Partial — G17's integer-literal/folded-storage range audit is complete: direct and contextual literals, folded scalar and aggregate storage … Remaining: the cross-phase pattern/interface items already deferred to Phases 24/27/46 (E0311 exhaustiveness, interface bounds)."
- designs: `docs/DESIGN.md` §tipos/nulidade (`design-design-md.md`), `docs/design/design-alignment.md` (`??`, `.Variant`, `match` expr).
- código verificado: `crates/ty/src/{kind,cx,tables,check,const_,const_generic,meta,layout,abi}.rs` (23.5k linhas; `check.rs` 17.9k, 89 `#[test]`).
- testes: `tests/typecheck` (55 `.tn`: 49 sobre E0314/folding), `tests/result`, `tests/optional`, `tests/enums`, `tests/meta` (≈15 E0314), unit em `ty/src/check.rs`.
- método: leitura + sondas com `target/debug/tn.exe check` (sem cargo), scratchpad; sondas citadas por rótulo.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P03.3.1 | `TyKind` (Bool Int Uint Float Char Str Unit Never Struct Enum Tuple Array Slice Func Optional Result Range Unknown Param Infer Error) | §3 | STALE | `ty/src/kind.rs:125 TyKind` tem +Class, Vector, Matrix, Simd, Mask, Ptr, NonNull, Pinned, AlignedPtr, RangeFrom/To/Full, TypeSet, PackTuple… | esboço da fase 3 |
| P03.3.2 | Interning: igualdade estrutural de TyId | §3,§5.1 | OK | `ty/src/cx.rs:mk` (interner) | sem teste unitário dedicado localizado (UNTESTED p/ "interning identity") |
| P03.3.3 | `Array(TyId, Const)`: comprimento faz parte do tipo | §3 | DEVIATES | `cx.rs:unify`: `(Array(x,_),Array(y,_)) => self.unify(x,y)` ignora comprimento | sonda y1: `let b: [i32; 4] = a` (a: `[i32;3]`) → **0 diagnósticos** (alta) |
| P03.4.1 | `check(...) -> {types, narrow, errors}` | §4 | DEVIATES | `check.rs` (CheckResult com dezenas de tabelas) | contrato real maior |
| P03.4.2 | Pos: toda expressao tem TyId; nenhum Infer sobrevive | §4,§6.2 | OK | `check::unbound_infers` percorre `types`/`call_substs`/`struct_instances`; `finish` faz `debug_assert` da pos-condicao (CR-ty-10) e um `let` sem anotacao cujo tipo nao fecha vira **E0306** (`let e = Err(2)`, `let o = none`) | testes `no_inference_variable_survives_a_successful_check` e `an_open_binding_is_e0306`; `tn test tests` 1617 |
| P03.5.2 | Unificação: Never compatível; occurs check; E0301 | §5.2 | PARTIAL | `cx.rs:unify`/`bind_var`; Never/Error/**Unknown** unificam com tudo | `Unknown` unifica com qualquer tipo (ver P03.5.7) |
| P03.5.3a | Literais default i32/f64 | §5.3 | OK | `cx.rs` int_vars/float_vars; sonda z8 | |
| P03.5.3b | Intervalo de literal inteiro após inferência → E0314 | §5.3 | OK | `check.rs:7452,9102,9257`; `tests/typecheck/integer_literal_*.tn` (9) | |
| P03.5.3c | Folding const/global/static: E0314 fora do tipo declarado | §5.3 (rev 6) | OK | `tests/typecheck/integer_folded_{const,global,static}_overflow.tn` | |
| P03.5.3d | Overflow da aritmética do avaliador i64/u64 → E0314 (rev 8) | §5.3 | OK | `integer_folded_{i64,u64}_evaluator_overflow.tn`, `…negation_evaluator_overflow.tn` | |
| P03.5.3e | Literal aninhado > u64::MAX → E0314 (rev 9) | §5.3 | OK | `integer_nested_literal_above_u64_{const,global,static}.tn` | |
| P03.5.3f | `meta function`: compound assignment e argumentos (rev 10–12) | §5.3 | OK | `tests/meta/meta_compound_*`, `meta_argument_*` (≈14) | |
| P03.5.3g | Agregados folded: folha a folha; shape mismatch = E4502 (rev 7,13) | §5.3 | OK | `integer_folded_{struct_field,tuple_element,slice_element,aggregate_boundaries}…` | E4502 emissão não verificada aqui (fase 45) |
| P03.5.3h | Sem conversão numérica implícita (E0301) | §5.3 | OK | sondas x1,x3,u9: `i32`→`i64`, `u8 = i32`, `x + 1.5` → E0301; `tests/typecheck/type_mismatch.tn` | |
| P03.5.4a | Binary: ambos numéricos e iguais | §5.4 | PARTIAL | sonda x1: `"a"+1`, `"a"<1`, `i32+f64` rejeitados; **`true + false` aceito** | operadores aritméticos sobre `bool` não rejeitados |
| P03.5.4b | Unary: `-` numérico; `!` bool; `~` inteiro | §5.4 | PARTIAL | sondas v5,x2: `-true`, `-"a"`, `~"a"`, `~1.5` → **0 diagnósticos**; `!1` → E0301 | só `!` é checado |
| P03.5.4c | Call: aridade/unify; E0303/E0304 | §5.4,§7 | OK | `check.rs` E0303 (18 sítios) E0304 (1); sondas u6,u7,k8; E0303: 3 `.tn`; **E0304: 0 `.tn`** | E0304 UNTESTED em `.tn` |
| P03.5.4d | Field: Struct/Enum/Tuple; E0206 | §5.4 | OK | `check.rs:11609,13537`; `tests/typecheck/unknown_field.tn` | spec §7 diz E0302 para "unknown field"; impl usa E0206 (fase 2 §7) |
| P03.5.4e | Index: base Array/Slice, índice inteiro | §5.4 | OK | sonda v4 → E0302 "not a valid index" | |
| P03.5.4f | StructLit: campos exatamente uma vez | §5.4 | OK | `tests/typecheck/struct_literal_{duplicate,missing,unknown}_field.tn`; sonda s1 E0303 | duplicado usa E0303 (código "wrong # args") |
| P03.5.4g | Is: scrut deve ser Unknown/Enum/Optional | §5.4 | MISSING | sondas v6,y7: `1 is string`, `x is i32` (x: i32) → 0 diagnósticos | forma aceita silenciosamente |
| P03.5.4h | TryElse: Result/Optional; E0307/E0315/E0316/E0317 | §5.4 | OK | `check.rs` E0307 (29), E0316 (1), E0317 (1); `tests/typecheck/try_non_result.tn`, `tests/optional/try_else_bind_optional.tn`, `tests/result/try_else_incompatible.tn`, `try_else_missing.tn` (parser) | |
| P03.5.4i | Block/If: ramos unificam; cond Bool | §5.4 | MISSING | sondas z2 `if (true){1} else {"a"}` e k5 `if (true){1}` (sem else) usados como valor → 0 diagnósticos | **aceito silenciosamente** (alta) |
| P03.5.4j | Return: unifica com tipo de retorno | §5.5 | OK | sondas z4, k6; v3 `return;` em i32 → E0301 | |
| P03.5.4k | Corpo/expressão final do corpo unifica com retorno | §5.5 (implícito) | MISSING | sonda k3 `function f(): i32 { "a" }` → 0 diagnósticos; v2 `function main(): i32 { if(..){return 1;} }` → 0; a9 `function f(): i32 { }` → 0 | tipo da expressão final e "queda sem return" ignorados (alta); MIR devolve valor indefinido |
| P03.5.4l | Range: bounds numéricos unificam (E0310) | §5.4,§7 | MISSING | sonda u4: `"a".."b"`, `1.5..2.5`, `true..false` → 0 diagnósticos; E0310 nunca emitido | |
| P03.5.4m | Closure tratada como Func | §5.4 | UNVERIFIED | fase 17 | |
| P03.5.5a | `let`: unifica init/anotação; sem init exige tipo | §5.5 | PARTIAL | sonda c1 → E0306 | spec diz "require init" (sem init e sem tipo = E0306) ok |
| P03.5.5b | Atribuição: lhs deve ser lugar mutável (E0305) | §5.5,§7 | MISSING | `rg "E0305"` em crates: 0 emissões; sondas u1 `p = 2`, u2 `p.x = 2` (param `read`), v1 `5 = x`, a3/a4/b1/d4 → 0 diagnósticos; MIR `--emit-mir u1` mostra `%0 = 2` | E1001 (`analyses/src/mir_access.rs:827-850`) cobre `read_locals`, mas não dispara em params `read` (sondas) |
| P03.5.5c | break/continue fora de laço → E0312 | §5.5,§7 | MISSING | `rg "E0312"`: 0 emissões; sonda a1/a2 aceita; `--emit-mir a1` produz só `return` | fase 05 spec §? atribui E0503 ("normalmente E0312"): ver `phase-05.md`; nenhum dos dois emitido na prática |
| P03.5.6 | Condições estritamente Bool → **E0309** | §5.6,§7,§9.2 | DEVIATES | `rg "E0309"`: 0 emissões; sondas e3,u5 → **E0301**; `tests/typecheck/non_bool_condition.tn` espera E0301 | DoD §9.2 (E0309) desmentido por teste do próprio repo |
| P03.5.7 | `Unknown` = tipo dinâmico seguro; só estreita via `is` | §3,§5.7 | DEVIATES | `cx.rs:unify`: `(Unknown,_)|(_,Unknown) => true`; sonda z1 `function g(u: unknown) { let n: i32 = u; }` → 0 diagnósticos | `unknown` converte para qualquer tipo sem estreitamento (alta, unsound) |
| P03.5.7b | Estreitamento `is`, `if let`, reset em escrita | §5.7,§6.7 | PARTIAL | `check.rs:narrowing_from_cond` (5507); `tests/typecheck/narrowing.tn` (run-pass) | sem compile-fail provando reset-on-write; sonda y7 prova estreitamento só p/ `i32` trivial |
| P03.5.8 | Padrões: Result/Tuple/Struct/Enum/Literal; E0308 | §5.8,§7 | PARTIAL | sonda u3 `if let (a,b) = 5` → E3901 (código fora da faixa); E0308 nunca emitido; sonda e1 `if let Some(v) = 5` aceito (ver phase-01) | códigos diferentes do spec |
| P03.5.8b | `if let`/`while let` com scrutinee não-opcional | §5.8 | DEVIATES (intencional) | sonda k4 aceita `while let x = n`; commit 9535fd3 "bare conditional binding over non-optional is irrefutable" | spec silenciosa; decisão não registrada em §11/§12 |
| P03.5.9 | `for x of e`: iterável tipado | §8 | PARTIAL | `check.rs` emite E2401 (k2) mas **`for j of 5`** (k1) aceito sem diagnóstico | inteiro como iterável aceito |
| P03.6.* | Invariantes 1–8 | §6 | PARTIAL | ver acima (2: sondas; 3: ok; 5: DEVIATES via E0301; 6/7: narrowing UNTESTED) | |
| P03.7.* | E0301–E0317 | §7 | ver §2 | | |
| P03.8.* | Plano: E0301–E0312 "cada um"; `try` E0307/E0315/E0316/E0317 | §8 | PARTIAL | ver §2 | E0305, E0308–E0310, E0312 inexistentes |
| P03.9.5 | Dump de tabela de tipos determinístico | §9.5 | UNVERIFIED | sem dump | |

## 2. Diagnósticos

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

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial" | verdadeira, subestima | 5 códigos nunca emitidos + lacunas silenciosas (§6) |
| G17 literal/folded range audit complete (literais diretos/contextuais, agregados, locais static, genéricos, evaluator, nested > u64, meta compound/arg, substituições genéricas) | verdadeira | 49 `.tn` de E0314 em `tests/typecheck`+`tests/meta`; 3 sítios em `check.rs` |
| "Remaining: E0311 exhaustiveness … deferred to 24/27/46" | falsa/STALE | `check.rs` emite E0311 (6 `.tn`: p.ex. `tests/enums/*`; sonda u8) |
| "interface bounds" diferido | não verificado nesta fase (phase 24) | |
| "wide-integer `print` closed (G18, phase-07 rev 5 / phase-08 rev 6)" | verdadeira quanto às revisões: phase-07 Revision 5 e phase-08 Revision 6 citam G18 | cabeçalhos dos plans |
| rev 14 `try … else` substitui `?` | verdadeira | E0307/E0315–E0317 |
| rev 2 `??` Optional coalescing, `.Variant`, `match` expr | `??` **falsa** (token inexistente; ver phase-01), `.Variant` verdadeira (sonda g2), `match` expr **falsa** (não parseia em posição de valor, ver phase-01 sondas p1–p3) |

## 4. Design ↔ spec

- Spec §5.7 diz estreitamento produz `NarrowEnv` por NodeId; impl usa `HashMap<DefId, TyId>` (`narrowing_from_cond`). Contrato difere, efeito equivalente.
- rev 2 afirma `??` tipado; não existe forma-fonte (lexer). Lacuna de implementação cruzando fases 1/3.
- Spec §11.6 "Never compatible" ok; spec não menciona que `Unknown` unifica com tudo (código assume resposta; design diz "safe dynamic type").
- `if let` com scrutinee não-opcional: código assume "irrefutável" (commit 9535fd3); spec §5.8 só descreve refutável.
- OPEN §12: "Full union types … minimal support" e "Interface bounds: none" — superadas por fases 24+/46; spec 03 não atualizada.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | TyKind real ~2× maior; sem Class/Ptr/Vector etc. |
| algoritmo por pass | 1 | unificação ok; sem regras de coerção `Unknown`, comprimento de array, `if` sem else como valor, tipo da expressão final de bloco |
| exemplo trabalhado | 0 | nenhum fonte → tipos |
| tabela de erros | 1 | 5 códigos nunca emitidos; E0302 vs E0206; código de duplicado em literal |
| interfaces | 1 | `check` não descreve CheckResult real |
| critérios de aceite | 1 | DoD §9.2 (E0309) não corresponde ao teste do repo |

## 6. Gaps candidatos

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
| (**fechado**, A03-12) `let e = Err(2)` e `let o = none` sem anotacao deixavam `Infer` no tipo e passavam; agora sao **E0306** no binding (e a pos-condicao de §4 e verificada por `unbound_infers` + `debug_assert` no `finish`) | impl-defect | P03.4.2 | baixa | ty |
| E0304 sem `.tn`; narrowing sem compile-fail de reset | test-missing | P03.5.4c, P03.5.7b | baixa | 2026-11-01 |
| Banner stale (E0311) | spec-defect | — | baixa | docs |
| Calling a method that does not exist on `string` (`name.to_upper()`) reports E0302 "field access on a non-struct type" plus E0304, with no "no method on string" message and no hint that `string` has no methods — **corrigido 2026-10-24 (A03-15)**: ty/check.rs `check_call`: E0302 unica `no method `x` on type `T`` para string e escalares; E0304 em cascata removido; tests/methods/string_unknown_method.tn, scalar_unknown_method.tn | impl-defect | E0302, E0304 | média | ty |
| One missing `try` before a `Result`-returning call (`parse("4") + 1`) produces three E0301 diagnostics and no hint to add `try` — **corrigido 2026-10-24 (A03-16)**: ty/check.rs `check_binary`: E0301 unica com a dica `try <expr> else <fallback>`; cascata suprimida; tests/typecheck/result_operand_without_try.tn | impl-defect | E0301 | média | ty |
| `+` on two `string` values (`"hi " + "there"`) produces two E0301 "requires a numeric operand" diagnostics and no hint about what to use instead — **corrigido 2026-10-24 (A03-17)**: ty/check.rs `check_binary`: E0301 unica `+` nao definido para `string`, com a dica do template `` `${a}${b}` ``; tests/typecheck/string_plus_string.tn | impl-defect | E0301 | média | ty |
| (**fechado**, A03-18) `return if ... else if ...` como expressao era ~O(n^3); o custo medido estava nas analises de MIR, nao no checker: `view_roots::analyze_env` rodava por body em `check_access` e em `check_scope_escapes`, e `closure_env` re-executava o dataflow por body num ponto fixo mesmo sem closures. Bodies so com escalares pulam o dataflow de views (nao ha view possivel) e um programa sem `ClosureCtor` retorna de `closure_env` cedo. Tempos (debug): 128 niveis 116 ms, 256 80 ms, 512 133 ms (antes: 9 s / 67 s / 577 s); teste `if_chain_perf` guarda 256 niveis sob 10 s | perf | P03.5.4 | media | analyses/mir_access (nao ty/check.rs) |
| `x is T` com `x` enum, optional ou `Result` compila (o checker os lista como testaveis, P03.5.4g) mas o backend LLVM so emite o teste para classe e interface e devolve `false` constante nos demais: `s is Shape` com `s: Shape` e `some is Dog` com `some` guardando um `Dog` imprimem 0. Resposta errada silenciosa. Decisao tomada: implementar o teste de tag (nao rejeitar), **depois de fechar os gaps abertos**; a semantica de `opt is T` ("tem valor" ou "o valor e um T") precisa de decisao do dono antes da spec 03 §5.4g e do codegen. Probe `probes/A03-19.tn` | impl-defect | P03.5.4g | média | ty, codegen-llvm |
| `enum is Variante` nao tem grafia: a regra `refine` da fase 03 §5.7 manda um teste de tag para "o enum contra uma de suas variantes", mas o alvo do `is` e resolvido como tipo e uma variante nao e um tipo (`s is Shape.Circle` e E0202 "cannot find type `Circle`"). Dependia da escolha da grafia pelo dono (A03-19 fechou o resto: optional, o proprio enum e `Result`). Probe `probes/A03-20.tn` | design-open | P03.5.7 | média | spec 03, ty |
| `x ?? y` com `x: T??` (um optional aninhado) e `y: T?` passa na checagem e gera IR invalido: `lower_coalesce` decidia "re-embrulha o payload em `some`" por "o tipo do resultado e um optional", e quando o proprio `T` e opcional o resultado `T?` tambem e, entao a forma `T? ?? T` era confundida com `T? ?? T?` (clang: `%t18 defined with type { i1, i32 } but expected i32`, E0803). **Corrigido na mesma mudanca** (a forma e decidida por o resultado ser o payload ou o payload embrulhado). Probe `probes/A03-21.tn` | impl-defect | P03.5.4n | média | hir |
| `x ?? none` com `x: T??`: o §5.4n escreve `T? ?? T -> T` e `T? ?? T? -> T?` e o literal `none` cabe nas duas quando `T` e opcional (forma 1: `none : T`; forma 2: `none : T?`), mas a spec nao diz qual vence. **Mitigado em parte (rev 24, 2026-11-04):** o aviso W0301 torna a escolha visivel no `none` nu e explica o E0301; o significado nao mudou e a regra de desempate segue em aberto. O checker sempre escolhe a forma 2 e o tipo esperado nao desempata: `let a: i32?? = x ?? none` compila e `let a: i32? = x ?? none` e E0301 (`expected i32?, found i32??`). Probe `probes/A03-22.tn` | spec-defect | P03.5.4n | baixa | spec 03, ty |

## 7. Dados de conversão v2

- Para `docs/status/phase-03.md`: linhas 3–34 (histórico rev 2–14, mover para CHANGELOG), 36–44 (banner), §5.3 bullets rev 6–13 (G17) como regra normativa compacta + tabela de testes; §9 DoD (estado).
- Mapa por regra não-OK: unify → `ty/src/cx.rs:unify` (Array: comparar `Const`; Unknown: restringir), checagem de blocos/if → `ty/src/check.rs` (`check_block`/`check_if`; expressão final vs `ret`), laços → contexto de laço no `check.rs` (flag/pilha) p/ E0312, atribuição → ramo `ExprKind::Assign` em `check.rs` (validar place + mutabilidade → E0305), unários/binários → `check_unary/check_binary`, range → ramo `ExprKind::Range` (E0310).
- Exemplo trabalhado: `tests/typecheck/narrowing.tn` (`unknown` + `is`, `T?` + `if let`).
- Incógnitas: onde exatamente `check.rs` trata cada ramo (arquivo de 18k linhas; requer spike de localização); regra desejada para `Unknown` (gradual vs. só via `is`).
