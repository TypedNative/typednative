# Auditoria — Phase 50, área B: valores e protocolos (§3: Result, comparação, Range, Iterator, Hash)

Spec: `docs/plans/phase-50-core-standard-library.md` §3.1–§3.5 (linhas 213–372), §9.5#5–#11, §8.4 P50-06/P50-08.
Código: `crates/resolve/src/stdlib.rs` (`CORE_CMP` l.37, `CORE_RESULT` l.315, `CORE_ITER` l.324, `CORE_RANGE` l.482, `CORE_HASH` l.524); `crates/ty/src/check.rs` (`result_def` l.269; ranges `TyKind::Range*`; E2401; E4805 l.14824); `crates/resolve/src/prelude.rs`.
Testes: `tests/layers/{comparison_protocols,comparison_extension_ambiguity,equatable_missing_method,comparable_missing_method,not_object_safe_equatable,hash_protocols,hash_missing_equals,hash_not_object_safe,hash_import_required,hash_char,hashable_satisfies_equatable_bound,core_cmp_*,core_primitive_*,core_default_hasher_new,range_family,range_full,range_members,range_members_missing,slice_range_bounds,iterator_interface,iter_*}.tn`, `tests/collections/{range_*,ranges,for_in,slice_basics}.tn`, `tests/result/*.tn` (7), `tests/optional/*.tn` (8).
Sondas (scratchpad): range endpoints `r1.tn`, `a==b`/`a<b` em struct, `is` com argumento de interface, `try 5 else 0`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P50.3.1.1 | `Result<T,E>` é enum **de biblioteca** com `@extraction_target`/`@must_handle`; o compilador não conhece o nome | §3.1, Design §6 | DEVIATES | `stdlib.rs:315` `CORE_RESULT` é só comentário ("compiler-provided"); `ty/check.rs:269 result_def: builtin_type_def(defs,"Result")`, `check.rs:2100 if name=="Result"`; `resolve/table.rs:306` semeia "Result" | o compilador conhece o nome. Banner admite ("Result stays a compiler builtin"); a spec §3.1 e §2.5 ("não pelo spelling") não foram emendadas |
| P50.3.1.2 | `try e else …`: E0307 (alvo não Result/T?), E0315 (sem else), E0316 (`else (let error)` em `T?`), E0317 | §3.1 | OK | `tests/typecheck/try_non_result.tn` (E0307), `tests/result/try_else_missing.tn` (E0315), `tests/optional/try_else_bind_optional.tn` (E0316), `tests/result/try_else_incompatible.tn` (E0317) | E0317 "sugere Result.map_error": não verificado |
| P50.3.1.3 | Extração condicional que pode rejeitar `@must_handle` exige caminho de rejeição: E4603 | §3.1 | OK | `ty/check.rs:5869`; `tests/enums/must_handle_missing_rejection.tn`, `must_handle_elseif_unterminated.tn` | |
| P50.3.1.4 | `T?`/`none` não é enum de biblioteca | §3.1 | OK | `tests/optional/{none,iflet_some,struct_optional_field}.tn` | |
| P50.3.1.5 | Igualdade/ordem/hash em `Result` seguem protocolos comuns quando bounds satisfeitos | §3.1 | MISSING | `rg 'Result.*implements'` em `stdlib.rs`: nenhum; P50-08-R9 adia derivação | spec §3.1 promete; §3.5/§8.3 adiam. Contradição interna leve |
| P50.3.2.1 | `Equatable`/`Comparable` declarados com `equals`/`compare(read self, read other: Self)` em `core.cmp` | §3.2 | OK | `stdlib.rs:CORE_CMP`; `tests/layers/comparison_protocols.tn` | |
| P50.3.2.2 | `Ordering` prelude-active | §3.2/§2.5 | OK | `prelude_activation.tn` | |
| P50.3.2.3 | Conformância nominal, sem estrutural | §3.2 | OK | `equatable_missing_method.tn` (E2501) | |
| P50.3.2.4 | **Sem sobrecarga de operadores**: `==`/`<` em tipo de usuário não despacham para `Equatable`/`Comparable`; "type error" (§9.5#9) | §3.2, §9.5#9 | **DEVIATES (aceita silenciosamente + miscompila)** | sondas c1/c2: `struct P{x:i32}; a < b` e `a == b` passam em `tn check`, e `tn run` falha em `clang` "icmp requires integer operands" (E0803). Ocorre com e sem `implements Equatable` | nenhum teste `.tn` afirma a rejeição; a spec §9.5#9 promete type error. Banner (rev 72) reconhece só para enum fieldless |
| P50.3.2.5 | Empate entre 2 extensões ativas com `equals` → **E2802** (nunca pick silencioso) | §3.2, §9.2, §9.5#5 | DEVIATES (código) | `tests/layers/comparison_extension_ambiguity.tn` espera **E4805**; o próprio teste diz "E2802 … this compiler does not implement" | spec cita código que o compilador não tem; spec-defect/STALE (§7 reusa E2802 da Phase 24) |
| P50.3.2.6 | `Hashable`/`Equatable` como valor de interface: E2506 | §3.5, §9.5#11 | OK | `not_object_safe_equatable.tn`, `hash_not_object_safe.tn` | |
| P50.3.3.1 | Família `Range/RangeInclusive/RangeFrom/RangeTo/RangeToInclusive/RangeFull` como structs de biblioteca em `core.range` | §3.3 | DEVIATES (aceito) | `stdlib.rs:482 CORE_RANGE` = comentário; seis `TyKind` do compilador; P50-10 | classificado como "implementation freedom" pelo banner; a spec §3.3 ainda mostra as structs como declaração normativa |
| P50.3.3.2 | Açúcar `a..b`, `a..=b`, `a..`, `..b`, `..=b`, `..` constrói o tipo certo | §3.3 | OK | `tests/layers/range_family.tn`, `range_full.tn`, `range_members.tn` | |
| P50.3.3.3 | `Range` vazio se `start >= end` (não reverso, sem erro) | §3.3, §9.5#10 | UNTESTED | sonda r1 (`5..5`, `7..3` → 0 iterações); `tests/collections/ranges.tn` só usa `1..4` | nenhum `.tn` afirma o caso vazio |
| P50.3.3.4 | `start..=T::MAX` termina sem overflow | §3.3, §9.5#10 | UNTESTED | sonda r1: `250u8..=255u8` → 6 iterações; `i8 127..=127` → 1 | nenhum `.tn` em `tests/collections`/`tests/layers/range*` toca MAX/255 (rg vazio); só o differential Rust citado no banner |
| P50.3.3.5 | `start..` no máximo do domínio "yields `T::MAX` then `none`" (§9.5#10) / "termina no máximo… yielding none" (§3.3) | §3.3 vs §9.5#10 | DEVIATES + conflito interno da spec | sonda r1: `253u8..` produz **2** valores (253, 254) — o máximo 255 **não** é produzido. `range_family.tn` comenta "the maximum is the exclusive successor bound" | §3.3 diz "termina no máximo"; §9.5#10 diz "yields T::MAX then none". O código segue a leitura exclusiva. Reportar conflito; não escolhido em silêncio |
| P50.3.3.6 | Descritores `..n`, `..=n`, `..` não iteráveis: E2401 | §3.3, §9.2 | OK | `ty/check.rs` E2401; `tests/collections/range_bound_descriptor{,_full,_inclusive,_of}.tn`; sonda b6 | |
| P50.3.3.7 | Bound-descriptor em slice = sub-view alocação-livre | §3.3 | OK | `tests/layers/slice_range_bounds.tn`, `tests/collections/slice_basics.tn` | |
| P50.3.3.8 | Endpoints `r.start`/`r.end` por forma; ausente = E0302 | §3.3 (rev 64) | OK | `tests/layers/range_members.tn`, `range_members_missing.tn` | |
| P50.3.3.9 | Iteração não-inteira adiada (P50-06-R4) | §3.3 | DEFERRED | — | não sondei se `for c in 'a'..'e'` é rejeitado com diagnóstico |
| P50.3.4.1 | `Iterator<T>` com `next(write self) -> T?`, prelude-active | §3.4 | OK | `stdlib.rs:324`; `tests/layers/iterator_interface.tn`, `prelude_activation.tn` | |
| P50.3.4.2 | `while (let v = it.next())` compõe | §3.4 | OK | `tests/optional/while_let_stateful.tn` | |
| P50.3.4.3 | `core.iter.IteratorMethods` com `map/filter/fold/enumerate/take/skip`; import `core.iter` não ativa | §3.4 | OK | `stdlib.rs:CORE_ITER` (`extend<T> IteratorMethods for Iterator<T>`); `tests/layers/iter_extension_pack{,_generic}.tn`, `iter_adapter_pack.tn` | assinaturas "abertas" na spec ficaram só no CHANGELOG rev 58 (§3.4 diz "exact adapter signatures are Phase 48/I2 work") |
| P50.3.4.4 | Adapters ficam em `core` sem heap (§2.3) | §2.3, §3.4 | UNVERIFIED | adapters guardam `inner: Iterator<T>` (valor de interface); `tn check` emite P1900 "interface handle requires managed storage (Heap+Traced)" para valores de interface | não consegui confirmar se o armazenamento do adapter exige GC; se sim, `core.iter` tem dependência de heap/GC oculta |
| P50.3.4.5 | P50-06-R5: `Iterator<T>` vs `IterProtocol` da Phase 24 reconciliados | §3.4/§8.4 | DEFERRED | `docs/plans/phase-24*.md:132` ainda cita `IterProtocol` | residual declarado, dono Phase 24 |
| P50.3.5.1 | `Hashable extends Equatable`; `hash(read self, write hasher: Hasher)`; `Hasher` 15 métodos; `DefaultHasher` + `DefaultHasher.new()` | §3.5 | OK | `stdlib.rs:524-` ; `core_default_hasher_new.tn`, `hash_protocols.tn` | |
| P50.3.5.2 | `Hashable` sem `equals`: E2501/E2508 | §3.5 | OK (E2501) | `hash_missing_equals.tn`; E2508 sem teste | |
| P50.3.5.3 | `T: Equatable` aceita implementer de `Hashable` | §3.5 (adotado) | OK | `tests/layers/hashable_satisfies_equatable_bound.tn` | |
| P50.3.5.4 | `value.hash(h)` por bound `T: Hashable` não é E4810 | §3.5 | OK | `hash_protocols.tn` | |
| P50.3.5.5 | `-0.0` e `0.0` hasheiam igual | §3.5 | OK | `stdlib.rs:761-782` (canonicaliza `self == 0.0`); `hash_protocols.tn:62`, `core_primitive_hashable.tn` | |
| P50.3.5.6 | `NaN` hasheia a um padrão canônico determinístico; não é chave utilizável | §3.5, §9.3 | PARTIAL / UNTESTED | código escreve `self` cru (`write_f64(self)`), sem canonicalizar payload NaN; nenhum teste com NaN (`rg 'NaN' tests/layers/hash*` vazio) | inócuo para `Map` pois `NaN != NaN`, mas diverge do texto |
| P50.3.5.7 | Float `Comparable`: não especificado para NaN | §3.2 | DEVIATES (leve) | `stdlib.rs:287-310`: `compare(NaN, x)` → `Ordering.Equal` enquanto `equals(NaN,NaN)` é `false` — viola a lei `compare==Equal ⇒ equals` | código documenta como "defined outcome"; spec não define |
| P50.3.5.8 | Conjunto v1: escalares, `String`, `StringSlice`, `Array<T,N>`/`Slice<T>` quando `T: Hashable` | §3.5 | DEFERRED | escalares/`String`/`StringSlice`: `stdlib.rs:673-780, 1983, 2157`; **`Array<T,N>`/`Slice<T>`: ausente** (banner: "recorded roadblock") | spec §3.5 e §9.4 ainda listam o conjunto completo; MVP audit move a metade p/ Phase 01/54. **Entrega pela Fase 54 I5 (condicionada a 54-B1/B2); ver §8.3 — um implementador sintético não é o caminho** |
| P50.3.5.9 | `DefaultHasher` determinístico e sem seed; sem alocação | §3.5 | OK | `state: u64` FNV-like (`stdlib.rs:524+`) | |
| P50.3.5.10 | Hashing custom em `Map`/`Set` adiado (R2); derivação (R9) adiada | §3.5/§8.3 | DEFERRED | — | forma não suportada: `Map<K,V,H>` não existe → erro de aridade (não sondado) |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E0307 | §3.1 | `ty/check.rs` (try) | `tests/typecheck/try_non_result.tn` | OK |
| E0315/E0316/E0317 | §3.1 | `ty/check.rs` | `tests/result`, `tests/optional` | OK |
| E4603 | §3.1/§9.1 | `check.rs:5869` | `tests/enums/must_handle_*.tn` | OK |
| E2401 (range) | §3.3 | `check.rs` | 4 `.tn` | OK |
| E0302 | §3.3 (rev 64) | `check.rs` | `range_members_missing.tn` | OK (órfão na tabela §7: não listado) |
| E2501 | §3.5 | Phase 24 | 3 `.tn` | OK |
| E2508 | §3.5/§7 | — | nenhum | UNVERIFIED |
| E2506 | §3.5 | `check.rs` | 2 `.tn` | OK |
| E2802 | §3.2/§9.2/§9.5#5/§7 | **nunca** (compilador usa E4805) | teste espera E4805 | STALE/DEVIATES |
| E4810 | §3.5 | — | (negativo "não ocorre") | n/a |

## 3. Banner (I2)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "§3.3 range … distinct types; range bound on slice lowered to allocation-free sub-view (rev 60)" | verdadeira | `slice_range_bounds.tn`, `range_bound_descriptor*.tn` |
| "all six forms nameable; `start..` bounded by the element domain maximum (rev 63)" | verdadeira com ressalva | nomeáveis sem import (ver área A); maximum exclusivo (sonda r1) |
| "core.iter.IteratorMethods carries all six members (rev 58)" | verdadeira | `CORE_ITER` |
| "primitive implementer resolves end to end … (`String`/`StringSlice` conform …)" | verdadeira | `stdlib.rs:1983,2157` |
| "`Array<T,N>`/`Slice<T>` half remains — recorded roadblock (E0202/E0002), owned by Phase 01/54" | verdadeira (nada declara) mas **não está em §8.3/§8.4 como linha própria** | só no banner e na "MVP completion audit" |
| "I2 **Partial**" em §10.2 vs "Done (with recorded deferrals)" no banner | inconsistente | ver área A |
| "an interface value type carries its arguments … a parameterized target no longer accepts an implementer of another instantiation (E0301) (rev 57)" | PARTIAL | `is` não compara argumentos: sonda i1 `b is Reader2<u8>` → **verdadeiro** para `Base implements Reader2<i32>` (spec §8.4 P50-I4-R2 admite) |

## 4. Design ↔ spec (resumo; detalhe no relatório de design)
- Design §7 (`Equatable`/`Comparable`) — adotado em §3.2; operador `==` no design? spec adia (P50-06-R2); código aceita `==` em struct (ver acima) — **conflito spec ↔ implementação**.
- Design §8 (range) — adotado §3.3.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| Modelo de dados | 2 | — |
| Algoritmo | 1 | §3.3 vs §9.5#10 divergem no máximo do domínio de `start..` |
| Exemplo trabalhado | 1 | só snippets de declaração; sem fonte→HIR→C |
| Tabela de erros | 1 | E2802 inexistente no compilador; E0302 ausente da tabela |
| Interfaces entre estágios | 1 | "built-in `for` lowering" referenciado sem contrato |
| Critérios de aceite | 2 | §9 detalhado |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| G-B1 `a == b`/`a < b` em struct de usuário aceitos pelo checker e quebram no LLVM (E0803), sem diagnóstico de tipo; spec exige type error | impl-defect | P50.3.2.4 | **alta** (aceita silenciosamente / miscompila) | ty (`check.rs` binário), Phase 24 |
| G-B2 `x is Iface<U>` ignora argumentos de tipo (verdadeiro p/ instanciação errada) | impl-defect (registrado) | §3.4/P50-I4-R2 | média-alta | Phase 27/52 |
| G-B3 §3.3 vs §9.5#10 conflito sobre `start..` no máximo; código = máximo excluído | spec-defect | P50.3.3.5 | média | spec |
| G-B4 E2802 citado em §3.2/§9.2/§9.5#5/§7; compilador usa E4805 | spec-defect | P50.3.2.5 | baixa | spec |
| G-B6 float `compare` com NaN retorna Equal, `equals` retorna false (lei quebrada) | spec-defect | P50.3.5.7 | baixa | spec/stdlib |
| G-B7 `Result` não é biblioteca (§3.1 afirma enum de biblioteca); spec não emendada | spec-defect | P50.3.1.1 | baixa | spec |
| G-B8 sem teste `.tn` para `start>end` vazio, `..=MAX`, NaN hash | test-missing | P50.3.3.3/4, P50.3.5.6 | baixa | 2026-11-01 |
| G-B9 `Result` ==/hash prometidos (§3.1) mas ausentes | spec-defect | P50.3.1.5 | baixa | spec |
| (**fechado**, A50-values-protocols-09) G-B10 `let r: Result<(), E> = Ok(());` é E0301 (`expected Result<(), enum>, found Result<void, _>`) embora a rev 46 documente `Ok(())` como a grafia do payload unit; `tests/layers/core_io_protocols.tn` só usa `Result<void, E>`, então a grafia de tipo `()` nunca foi exercida. Decisão pendente do dono: `()` e `void` são o mesmo tipo (alias) ou distintos (e a anotação deve ser recusada com mensagem clara). Probe `probes/A50-values-protocols-09.tn` (`check`, `rejects:E0301`); a correção é mudança de compilador com fixture run-pass/compile-fail | design-open | P50.3.1 | baixa | ty (unificação de `void`/`()`), spec |

## 7. Dados v2
- Mover para status: parágrafos "**Implementation (2026-09-29)**" de §3.4 e §3.5, e o bloco "Landed … Remaining" de §3.3 (l. ≈290–296).
- Mapa: `==`/`<` binário — `ty::check` (expressão binária) precisa restringir operandos a tipos primitivos (ou despachar para `equals`/`compare`); `range` — `TyKind::{Range,RangeFrom,RangeTo,RangeFull}`; iterador — `ForProtocol { next, substs, elem, opt }`.
- Incógnita: custo/armazenamento de `Iterator<T>` value dentro de adapters sob `--strict-memory` (spike).
- Não auditado: lowering do `for` sobre `RangeInclusive` com tipo `i64/u64` no MAX; `RangeInclusive` exausto; E2508.
