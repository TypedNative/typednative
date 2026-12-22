# Auditoria — Phase 52 Construction, Casts & Runtime Type Operations

## 0. Cabeçalho

- **spec:** NÃO EXISTE. Só há o Feature Plan `docs/plans/phase-52-construction-casts-runtime-type-operations-plan.md` ("PARTIALLY READY for Specification drafting; not a frozen phase"; sem `Revision:`). Não há linha da fase 52 em `docs/plans/README.md` nem em `docs/IMPLEMENTATION_PLAN.md` (só `E52xx` "unallocated", l.155). Estado de implementação vive em `docs/plans/CHANGELOG.md` + `docs/GAP_CLOSURE_PLAN.md` G23 (l.48).
- **banner:** nenhum. Equivalente: "Adopted slices" (Plan l.5–18) e "Implementation note (2026-10-02)" (Plan l.109): "Every adopted slice above is landed with both-backend differentials".
- **design:** `docs/design/typednative_phase_52_construction_casts_runtime_type_operations_rev3.md` §§1–89 (§85 freeze candidates, §86 open, §87 required tests). Relatório: `docs/audit/design-typednative_phase_52_construction_casts_runtime_type_operations_rev3.md`.
- **código verificado:** `crates/ty/src/check.rs` (`try_cast` l.10492; `wrapping_cast` 10612; `saturating_cast` 10651; `round_cast` 10691; `underlying` ~10387/12184–12210; `reject_empty_interfaces` ~2890 → E2405; `Is` 5509/6713), `crates/hir/src/lower.rs:3562–3595`, `crates/hir/src/data.rs:599–614`, `crates/mir/src/data.rs:253–277` (lowerings wrapping/IntToFloat), `crates/resolve/src/scope.rs:163–169` (nomes `try_cast`/`wrapping_cast`/`saturating_cast`/`round_cast` como builtins).
- **testes:** `tests/layers/cast_*.tn` (exact, widen, narrow, float, int_to_float, wrapping, saturating, saturating_float, round, downcast, enum_repr, interface_source, interface_struct + 5 `*_unsupported`), `tests/layers/{math_trunc,enum_underlying,enum_underlying_unsupported,is_interface_source,is_interface_to_interface}.tn`, `tests/interfaces/{interface_empty_unsupported,interface_inherits_requirement}.tn`; Rust `crates/driver/tests/codegen.rs` `phase52_*_differential` (18 testes, l.9847–12325).

**Regra vs. inventário.** O Plan declara explicitamente "no implementation algorithm is frozen here" e "Exact diagnostic codes and wording remain a Specification decision". Logo nada é normativo ainda; a coluna "Fonte" cita a linha do Plan/Design que a implementação assumiu como regra (adotada) ou o que ficou inventário (OPEN).

## 1. Inventário de regras

ID = `P52.<§Design>.u<k>`; "A" = adotada (landed segundo o Plan), "I" = inventário (OPEN/CONSTRAINED).

| ID | Regra (1 linha) | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P52.4-9.u1 | Construção direta/parcial: falha dropa exatamente componentes inicializados (52A-R1, P52-01 CLOSED) | Plan 52A / D §4–9 | UNVERIFIED | `rg` não acha teste/fixture 52A-específico; nenhum `make`/emplace em `UniquePtr` (`stdlib.rs:1138–1171`: só `try_new`-like) | Plan: "PARTIAL: P52-09". Sintaxe/Default protocol OPEN; nenhum diagnóstico, apenas ausência |
| P52.4-9.u2 | Construção nomeada / protocolo `Default` | D §8–9, P52-09 | MISSING | `rg "interface Default" stdlib.rs` = 0 | Aceita? Não: não existe forma-fonte; sem silêncio |
| P52.4-9.u3 | `FixedAddress` + construção direta; `UniquePtr<FixedAddress>.make` | D §87 Construction | MISSING | sem `make` | |
| P52.11-17.u1 | Coerção implícita lossless (i16→i32, f32→f64, i16→f32) (52B-R1, P52-02 OPEN) | D §11, §87 | MISSING (diagnosticado) | probes: `let b: i64 = a_i32` → E0301; `i16 + i32` → E0301 (check.rs mismatch) | Conflito com Phase 03 §5.3 aberto (Plan §5). O Plan §8 marca "LANDED" a linha §§10–22 com ressalva só para *narrowing implícito*; a ausência da coerção/promoção implícita *wide* não é mencionada |
| P52.12-13.u1 | Tipo comum lossless `i16+i32→i32`, `i32+f64→f64`; `i64+u64` rejeitado | D §12–13, §87 | MISSING | probes q1/q3/q5: todos E0301 (`f32+f64` também rejeitado) | Nada aceito silenciosamente; "i64+u64 rejected" cumpre-se por acidente |
| P52.15.u1 | Tipo de destino não controla subexpressões | D §15 | UNVERIFIED | sem coerção, trivialmente vale | |
| P52.18-19.u1 | `try_cast<T>(v)`: `some` sse exato, `none` senão; nunca trunca | D §18–19 / P52-03 | OK | `check.rs:10492`; `cast_exact.tn`, `cast_widen.tn`, `cast_narrow.tn`; probe r1 (u64↔i64, i32→f32 16777217, f64 2^31→i32, f64 1.8e19→u64, i64::MIN→i32) todos `none` | |
| P52.19.u2 | Float→int exige integral e dentro do range; NaN/∞ → none | D §19 | OK | `cast_float.tn`, `phase52_try_cast_float_differential` | -0.0→`some(0)` (probe r1) sem teste/decisão no Plan |
| P52.19.u3 | Resize float exato (`f64→f32` só se round-trip) | D §19, §87 | OK | `cast_float.tn` l.8–9 | |
| P52.37.u1 | int→float exato por round-trip | D §37 | OK | `cast_int_to_float.tn`; `phase52_try_cast_int_to_float_differential` | parte *implícita* de §37 MISSING (ver u1 acima) |
| P52.20-22.u1 | Refinamento de intervalo: `i16.contains(v)` / min-max prova narrowing (P52-09 OPEN) | D §20–22, §87 | MISSING (diagnosticado, enganoso) | probe q6: `i16.contains(v)` → E3506 "does not accept explicit type arguments" + E0301 | Plan marca OPEN. Mensagem E3506 não diz "não implementado" |
| P52.22.u1 | Narrowing compile-time exato dispensa cast | D §22 | MISSING | `let x: i16 = 5_i64` não testado; E0301 em q7 para valor não-literal | UNVERIFIED para literal |
| P52.24.u1 | `wrapping_cast<T>`: módulo largura; só inteiro | D §24 | OK | `check.rs:10612`; `cast_wrapping.tn`; `cast_wrapping_unsupported.tn` (E0302); probe `wrapping_cast<u8>(-129)=127` | |
| P52.25.u1 | Não existe `truncating_cast` | D §25 | UNTESTED | nome ausente de `scope.rs:163–169` | |
| P52.26.u1 | `trunc` float | D §26 | OK | `math_trunc.tn`, `phase52_float_trunc_differential` | |
| P52.29-31.u1 | `saturating_cast<T>`: clamp; NaN→0 (assunção registrada) | D §29–31 / P52-10 | OK | `cast_saturating.tn`, `cast_saturating_float.tn`; probe `saturating_cast<i8>(-129)=-128`, `<i32>(1e300)=INT_MAX` | NaN=0 é decisão do Plan (CONSTRAINED), não do Design |
| P52.32.u1 | `round_cast<T>` só alvo float; modo ties-to-even | D §32 | PARTIAL | `check.rs:10691`; `cast_round.tn`; outros modos OPEN (P52-10) | |
| P52.33.u1 | `round_cast<i32>` rejeitado (E0302) | D §33 | OK | `cast_round_unsupported.tn` | |
| P52.39.u1 | Overflow separado de cast; política de overflow runtime | D §39, P52-09 | MISSING | — | OPEN |
| P52.40.u1 | Cast comum não forja `NonNull`/ponteiro/pinned | D §40 | UNTESTED | probe t1: `try_cast<NonNull<u8>>(usize)`/`<Ptr<u8>>` → E0302; `rg` em `tests/` = 0 | Funciona; sem teste; E0302 também em struct alvo (t2) |
| P52.42-43.u1 | Upcast nominal / coerção a interface | D §42–43 | UNVERIFIED | Fase 24/27 (fora do escopo) | |
| P52.44.u1 | Interface vazia inválida (E2405) | D §44 | OK | `check.rs:~2896 reject_empty_interfaces`; `interface_empty_unsupported.tn` (`//~ ERROR E2405`) | Probe q8: `Any {}` → E2405 |
| P52.44.u2 | Requisito herdado conta (transitivo) | D §87 | OK | `interface_inherits_requirement.tn`; probe q9: `B extends A{}` aceito, `C extends Marker{}` E2405 | |
| P52.45.u1 | Marker interfaces só por mecanismo próprio | D §45 | DEFERRED | mecanismo OPEN (D §86) | `interface Serializable {}` → E2405: diagnóstico existe |
| P52.46.u1 | `is` predicado sem cópia | D §46 | OK | `check.rs:5509/6713`; `is_interface_source.tn`, `is_interface_to_interface.tn` | |
| P52.46.u2 | Branch verdadeiro recebe tipo refinado | D §46 | PARTIAL | só via binding `if (let d = try_cast<Dog>(x))`; refinamento de variável OPEN (P52-09) | Plan §3 declara satisfeito pela forma §47 |
| P52.47.u1 | Downcast `try_cast<Derived>(Base)` classe; falha `none` | D §47 | OK | `check.rs:10525`; `cast_downcast.tn` | Classes não relacionadas: aceito silenciosamente, resultado estático `none` (probe s2: `a is B`→false) — sem diagnóstico |
| P52.47.u2 | `try_cast<Interface>(classe)`: **recusado por decisão** - o itable do objeto aceito pertence à classe dinâmica, que um valor estaticamente construído não carrega | §2.7 item 5 | OK | `ty/src/check/type_member.rs` (E0302); `tests/layers/cast_unsupported.tn` | a recusa é a regra, não uma lacuna; a mensagem dizia "not implemented yet" e foi corrigida para citar a decisão |
| P52.48.u1 | Downcast preserva modo de acesso/posse | D §48 | OK | `tests/classes/downcast_read_cannot_mutate_e1001.tn` (**E1001**: mutar o payload de um `read` é recusado), `downcast_write_can_mutate.tn` (`9`: o `write` muta) e `tests/enums/owned_optional_payload_mutation.tn` (`90`: um opcional *owned* não é view, muta) | corrigido 2026-11-02, ver A52-10 |
| P52.49.u1 | Downcast de interface → classe / struct copiável; NeedsDrop recusado | D §49 | OK | `check.rs:10543–10560`; `cast_interface_source.tn`, `cast_interface_struct.tn` | recusa NeedsDrop = E0302 sem teste dedicado (UNTESTED) |
| P52.51.u1 | enum→repr `underlying()` | D §51 | OK | `check.rs:12184–12210`; `enum_underlying.tn`; `..._unsupported.tn` (E3902) | Decisão `repr()` vs `underlying()`: `underlying()` adotado (P52-06) |
| P52.52.u1 | repr→enum `try_cast<Enum>(int)`: membro ou `none` | D §52 | OK | `cast_enum_repr.tn` | |
| P52.50.u2 | Exemplo do design `@repr(u32) enum Status { Ok = 0, Pending = 1 }` | D §50 | DEVIATES | probe s3: `Fine = 0,` → E0002 "expected `}` to close the enum body" (e `Ok` → "expected variant name") | Valores explícitos de discriminante não parseiam; só repr denso 0..n-1. Phase 46 l.22 afirma "explicit discriminants". Impacta §52/FFI |
| P52.53.u1 | Enum com payload / sem `@repr` recusado (E0302) | D §53 | OK | `cast_enum_payload_unsupported.tn` | |
| P52.54-57.u1 | `TypeId`/`TypeInfo` não é identidade ABI persistente (52C-R3) | D §54–57 / P52-07 | UNVERIFIED | Fase 38/44/53 | Nenhuma barreira vista no código; regra de "uso acidental" sem teste |
| P52.58-84.u1 | 52D: `ConcreteTypeSet`, closed-set lowering, `Singleton<T>`, tagged union gerado | D §58–84 | MISSING | `rg ConcreteTypeSet|Singleton<` em `crates/` = 0 | P52-10/11 OPEN; sem forma-fonte aceita |
| P52.81.u1 | Sem `Any`/`AnyValue` universal | D §81 | OK | E2405 (u44.1); `rg AnyValue` fora de docs não executado | |
| P52.3.u1 | Não há `as` geral | D §3 | UNTESTED | probe q10: `a as u8` → E0002 | `tests/` sem fixture dedicado (UNTESTED) |
| P52.46.u1 | Refinamento por `is`; `unknown` como tipo dinamico seguro | §2.7 item 6 | OK (rev 4) | a caixa `{ info, payload }` (layout, conversao implicita, drop glue, `is` por identidade de `TypeInfo`, `try_cast<T>` de volta, E5409/E0313) | `tests/typecheck/unknown_parameter.tn`, `unknown_string_admitted.tn`, `unknown_aggregate.tn`, `unknown_try_cast.tn`, `unknown_non_copy_e5409.tn`, `unknown_print_e0313.tn`; `codegen.rs::unknown_box_builds_and_runs_on_llvm` |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2405 | Plan §3 52C; Phase 24 l.289 | `ty/src/check.rs:~2915` | `interfaces/interface_empty_unsupported.tn` | OK |
| E0302 | Plan §3 ("locked as **E0302**") | `check.rs:10506,10537,10556,10634…10722` (>8 sítios) | `cast_unsupported`, `cast_wrapping_unsupported`, `cast_saturating_unsupported`, `cast_round_unsupported`, `cast_enum_payload_unsupported` | OK, mas COLISÃO de código: `docs/plans/phase-03-type-system.md:296` define E0302 = "unknown field type / unknown field" |
| E3902 | (implícito, §51–53) | `check.rs:12207` | `enum_underlying_unsupported.tn` | OK, COLISÃO: `phase-39:110` define E3902 = `distinct` sem conversão explícita |
| E0307 | — | `check.rs:10492+` ("takes 1 argument") | sem teste | UNTESTED; Phase 03 l.301 define E0307 = `try` em alvo errado (fase 30/31 reusam para "wrong arg count") |
| E5409 | Phase 54 §2.7 item 6 (move de valor nao-`Copy` para `unknown`); a representacao rev 4 o usa para o payload da caixa e para o alvo de `try_cast` | `ty/src/check/mod.rs` (`coerce_unknown_value`), `ty/src/check/type_member.rs` (`try_cast`) | `typecheck/unknown_non_copy_e5409.tn` | OK |
| E3003 ("between different widths is not implemented") | Plan l.38 "retired" | removido (`rg "different widths" crates` = 0) | — | OK (retirado) |
| E3506 | (órfão para contains) | check.rs (`contains` com type-args) | — | Órfão: emitido p/ `i16.contains(v)` em q6 |
| E0301 | — | mismatch genérico | — | Órfão para "lossless coercion": é a única barreira de §11–17 |
| E52xx | `IMPLEMENTATION_PLAN.md:155` "unallocated" | — | — | Plan §4: "Exact diagnostic codes remain Specification decision" |
| "E0314 range guarantees" | Plan §5 | não verificado | — | UNVERIFIED |

## 3. Verificação do banner (Plan "Adopted slices" + Implementation note)

| Afirmação | Veredicto |
|---|---|
| "52B's exact `try_cast<T>` over the integer pairs ... narrower is runtime range test" | Verdadeira (cast_narrow.tn; probe r1) |
| "§24 `wrapping_cast` / §29 `saturating_cast` / §19 float source / §37 int source adopted" | Verdadeira (testes por seção) |
| "`round_cast` lands ... ties-to-even, locked by `phase52_round_cast_differential`" | Verdadeira (teste existe; mode não auditado em valor) |
| "52C Complete as specified ... `is` ... `try_cast<Derived>(Base)` ... E2405 (Phase 24 rev 12)" | Verdadeira para fixtures; "Complete as specified" é circular (não há spec) |
| "true-branch refinement is satisfied by §47's binding form" | Parcialmente: refinamento de variável não existe (OPEN, P52-09) |
| §8 linha 52B-R1/2: "LANDED (...)" | FALSA por omissão: coerção implícita lossless/promoção aritmética (§11–17, P52-02) é MISSING; E0301 em `i16 + i32` |
| §8 52D: "PARTIAL: P52-10/11" | Enganosa: nada de 52D existe em código (nem `ConcreteTypeSet`) |
| Implementation note: "stale `try_cast` comment ... corrected" | Verdadeira (comentário atual alinhado, check.rs:10493–10503) |
| §3: "§44–§45 interface-validation rule (E2405, Phase 24 rev 12)" | Verdadeira (phase-24 l.289) |
| Plan l.38: "`try_cast` **E3003** trigger is retired" | Verdadeira |

## 4. Design ↔ spec

- **Lacunas de spec (design não coberto por nenhuma regra normativa):** tudo — não há spec. Em particular §4–9 construção, §11–17 coerção/promoção, §20–22 prova de intervalo, §39 overflow, §58–84 (52D), §87 testes obrigatórios.
- **Design vs. código:** §50 usa discriminantes explícitos `= 0` (não parseia); §46 "true branch may receive a refined static type" (só por binding); §87 "i16.contains(i64_value) permits i16 assignment" (MISSING); §87 "i16 → f32 / i16 + i32" (MISSING).
- **OPEN do §86 já assumidos por código:** NaN saturante = `0` (assumido, Plan P52-10); `underlying()` (P52-06); `round_cast` default ties-to-even; marker-interface: nenhum (E2405 rejeita). "whether all classes expose dynamic TypeId": implícito (header vtable usado em `is`).
- **Conflito spec↔Phase 03:** P52-02 vs Phase 03 §5.3 "no implicit numeric conversion" aberto; implementação segue Phase 03 (E0301).

## 5. Qualidade da spec (0/1/2)

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados | 0 | não há spec; Plan é matriz de decisões |
| algoritmo por pass | 1 | só o teste de round-trip (§19/§37) está descrito em CHANGELOG, não no Plan |
| exemplo trabalhado | 0 | nenhum fonte→HIR→MIR |
| tabela de erros | 0 | códigos "remain a Specification decision"; E0302/E3902 reutilizados com semântica diferente |
| interfaces entre estágios | 0 | `HirExpr::{WrappingCast,SaturatingCast,RoundCast}`/`IntToFloat` não documentados |
| critérios de aceite | 1 | §87 do Design lista testes, não mapeia para fixtures |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Severidade | Dono |
|---|---|---|---|---|
| Plan §8 declara 52B "LANDED" sem dizer que coerção implícita lossless/promoção aritmética (§11–17, P52-02) não existe | plan-defect | P52.11-17.u1, P52.12-13.u1 | média | docs/plans fase 52 / Phase 03 |
| Não existe spec Phase 52; sem linha em README/IMPLEMENTATION_PLAN, sem `Revision`; regras adotadas só em CHANGELOG | spec-defect | todas | média | docs/plans |
| Discriminantes explícitos de `@repr` enum não parseiam (exemplo do Design §50, Phase 46 l.22) | impl-defect | P52.50.u2 | média (diagnosticado E0002; impede FFI com valores esparsos) | parser/Phase 46 |
| Colisão de códigos: E0302 (Phase 03), E3902 (Phase 39), E0307 | spec-defect | §2 | média | diag registry |
| `i16.contains(v)` retorna E3506 enganoso em vez de "range proof not implemented" | impl-defect | P52.20-22.u1 | baixa (diagnosticado) | ty |
| Downcast entre classes não relacionadas aceito silenciosamente (resultado constante `none`) | design-open | P52.47.u1 | baixa | 52C |
| Sem teste para: rejeicao de ponteiro por cast (§40), `as` ausente (§3), NeedsDrop em `try_cast` a struct, modo de acesso preservado (§48), E0307 | test-missing | varios | baixa | **corrigido**: `tests/layers/cast_pointer_target_rejected_e0302.tn`, `cast_needs_drop_target_rejected_e0302.tn`, `cast_wrong_arity_e0307.tn`, `cast_as_operator_absent_e0002.tn`, mais as três fixtures de acesso do A52-10 | 2026-11-02 |
| 52A construção / `Default` / `make` / 52D inteiramente ausentes, sem diagnóstico dedicado (apenas "não existe") | design-open | P52.4-9.*, P52.58-84.u1 | baixa | Fase 52 design (G23) |
| `-0.0` → `try_cast<i32>` = `some(0)` (**decidido**, A52-09: exatidão é sobre o valor; `-0.0 == 0.0` na linguagem; `tests/layers/cast_negative_zero.tn`) | design-open | P52.19.u2 | baixa | 52B |
| **Downcast de um valor `read` perde o modo emprestado** (corrigido): `try_cast<T>` a partir de um operando `read` devolvia um handle mutável e `c.campo = ...` era aceito e chegava ao objeto compartilhado | impl-defect | P52.48.u1 | alta | **corrigido 2026-11-02**: o lowering do HIR marca as *views* read-only (`params_read` + `view_locals`): um parâmetro `read`, um binding de padrão que extrai de uma view (incluindo o `some(c)` de um downcast) e uma store através deles é **E1001**; um opcional owned ou um operando `write` continua mutável. Probe `probes/A52-10.tn` passou de `prints:9` a `rejects:E1001` |
| `try_cast<usize>(b)` com `b: u8` (local `let b: u8 = 5;` ou payload de `a.get(0)`) passa pelo checker mas o LLVM sai invalido (`'%t1' defined with type 'i8' but expected 'i64'`, E0803 clang); o mesmo alargamento por parametro de funcao (`write_u8(value: u8)` -> `try_cast<u64>(value)`) funciona | impl-defect | P52.19 | média | codegen-llvm (cast exato de inteiro estreito para largo) |
| (**fechado**, A52-12) **`unknown` pode ser movido duas vezes**: com `function take(move x: unknown): void`, `take(a); take(a);` compila e roda (`11`), sem E0801, embora Phase 52 rev 4 declare que o box não é `Copy` (`type_copyable_of` cai em `_ => true` para `Unknown`) | impl-defect | P52.46.u1 | média | ty `meta::type_copyable_of`; probe `probes/A52-12.tn` (`prints:11`; fechado = `rejects:E0801`); **fechado 2026-11-21**: `type_copyable_of(Unknown)` é `false` (a lei `Copyable => !NeedsDrop`), e `try_cast<T>(unknown)` empresta o operando em vez de consumi-lo (o box fica do chamador); `tests/typecheck/unknown_aggregate.tn` passou a ler com `let read` (campo, elemento e tupla de `unknown` não são mais cópia); fixtures `unknown_moved_twice_e0801.tn`, `unknown_read_twice.tn` |
| (**fechado**, A52-13) **`==` entre valores `unknown` passa o checker e falha no clang**: `let b = a; print(b == b);` com `a: unknown` gera `icmp eq { ptr, ptr }` e o clang recusa com E0803 (diagnóstico de backend vazando; a regra correta é recusar no checker) | impl-defect | P52.46.u1 | baixa | ty check de comparação; probe `probes/A52-13.tn` (`rejects:E0803`; fechado = `rejects:E0301`); **fechado 2026-11-21**: `check_comparison_operands` recusa `unknown` com E0301 e a nota `is`/`try_cast`; fixture `tests/typecheck/unknown_equality_e0301.tn` |

Nenhuma forma aceita silenciosamente com semântica errada foi encontrada (probes numéricos r1 e enum todos coerentes).

## 7. Dados de conversão para o formato v2

- **Mover para `docs/status/phase-52.md`:** Plan l.5–18 (Adopted slices), §2 colunas "State" detalhadas de P52-03/04/06/10, §3 linha 52C "Complete as specified…", §8 coluna Readiness, Implementation note l.109.
- **Código por regra (estágio → arquivo):** resolve: `scope.rs:163–169` (builtins) → ty: `check.rs:10492–10730` (`try_cast`/`wrapping`/`saturating`/`round`), `12184–12210` (`underlying`), `~2890` (E2405) → hir: `lower.rs:3562–3595`, `data.rs:599–614` (`HirExprKind` casts) → mir: `data.rs:253–277` (WrappingCast, IntToFloat, FloatToInt, FloatResize) → codegen-c/llvm (differentials).
- **Para regras MISSING:** coerção implícita exige regra em `ty` (`unify`/binary op common-type) + revisão Phase 03 §5.3; refinamento de intervalo exige análise de fatos de predicado (inexistente; `contains` com type-args hoje E3506); discriminante explícito exige parser (`crates/parser`) + `enum_repr` em ty.
- **Exemplo trabalhado sugerido:** `tests/layers/cast_narrow.tn` (`try_cast<i16>(100_000_i64)` → `none`) atravessando check.rs:10492 → `HirExpr` → MIR range test → ambos backends.
- **Incógnitas (spike):** força da prova de intervalo (P52-09); modelo de posse de valor existencial aberto (P52-10); layout closed-set.

## Não auditado

Valor dos modos de `round_cast` (apenas existência do teste); Phase 24/27 para upcast/coerção a interface; `TypeId`/`TypeInfo` (Fase 38); construção parcial em Phase 37 (drop em falha) — procurada por fixtures, não confirmada; `tn test` não executado.
