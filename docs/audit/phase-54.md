# Auditoria — Phase 54 Fixed Arrays + Const Generics

## 0. Cabeçalho

- spec: `docs/plans/phase-54-fixed-arrays-const-generics.md`, **Revision 5** (frozen). Banner "Implementation status": "Partial — I1 (the const core) is implemented per the rev-2 §6 ledger; the fixed-array value increments (I2 …) and I3 (…) have landed; `AlignedPtr<T, N>` (§2.11) has landed …" (~500 palavras, linha 4).
- designs: `docs/design/typednative_phase_47_fixed_arrays_const_generics.md` ("phase_47" = fixed arrays, não async), `docs/design/phase-54-implementation-draft.md`, `docs/design/phase-54-generic-args-migration.md`; plano ad hoc `docs/superpowers/plans/2026-10-05-phase54-full-increments.md` (ver relatórios `design-*.md`).
- código verificado: `crates/ty/src/const_generic.rs` (`ConstTerm`, `normalize`, `canonical_eq`, instance key), `crates/ty/src/check.rs` (E5402 ~2611, E5403 ~2765, E5405 ~2696, E5406 ~8395, E5407 ~2622, E5404 `retarget_array_literal` ~4770, E5408 `reject_consuming_element_move` ~4818, E0301 índice constante ~13575), `crates/ty/src/layout.rs:array_size_align`, `crates/parser/src/expr.rs` (literal `[a,b]` só), `crates/resolve/src/lower.rs` (TypeRefKind::Array), `crates/resolve/src/stdlib.rs:1627` (`Array<T>` biblioteca).
- testes: `tests/arrays/*.tn` (27 casos + `.expected`), `tests/generics/*`, testes unitários Rust em `crates/ty/src/check.rs` (~16000–16420) e `crates/ty/src/const_generic.rs` (~290–410). Não executados.

Observação: **todos** os diagnósticos E5402–E5407 têm teste apenas como unit test Rust (não há `.tn` compile-fail); só E5408 tem `.tn`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P54.2.1.1 | `Array<T,N>` é fixo, N parte da identidade; `<T,3>`≠`<T,4>` | §2.1.1 | OK | const_generic.rs identidade; T: tests/arrays/fixed_array_two_instances.tn, fixed_array_const_instances.tn; unit check.rs:const_generic_instances_are_distinct_per_const_argument | |
| P54.2.1.2 | `[T;N]` é açúcar de `Array<T,N>` (canônico `Array<T,N>`) | §2.1.2 | DEVIATES | resolve/lower.rs:TypeRefKind::Array é a **única** grafia; nenhuma ocorrência de `Array<T, N>` em tests/ nem tratamento de `"Array"` em `crates/` | `Array<T>` é struct de biblioteca (stdlib.rs:1627); `Array<i32,3>` não é aceita como fixed array (cairia em aridade). Spec assume spelling canônico inexistente — ver G2 |
| P54.2.1.3 | `Slice<T>` distinto de `Array<T>` | §2.1.3 | OK | TyKind::Slice vs struct lib; T: tests/layers/core_array*.tn | |
| P54.2.1.4 | `vec/mat` não são aliases de array | §2.1.4 | UNVERIFIED | TyKind::Vector/Matrix separados em abi.rs | sem teste dedicado nesta fase |
| P54.2.2.1 | Parâmetro `const N: usize` participa de substituição | §2.2.1 | OK | T: tests/arrays/const_generic_extend.tn, const_size_generic_fn.tn, fixed_array_generic_fn.tn | |
| P54.2.2.2 | Domínio v1 só `usize`; outros = E5402 | §2.2.2 | PARTIAL | check.rs:2611,2649 emite E5402 só para literal/const **negativo**; `const_expr_value` aceita qualquer `ConstVal::Int` sem checar tipo declarado | `const K: i32 = 4; Buf<K>` aceito (silencioso); bool/char/enum não verificados; T: só unit check.rs:a_negative_const_argument_is_e5402 |
| P54.2.2.3 | Valores tipados canônicos; range de `usize` pelo alvo, não host | §2.2.3 | PARTIAL | `ConstValue::Usize(u64)` (const_generic.rs:34); `const_expr_value -> i64` | sem consulta ao alvo; HOST/TARGET separation UNVERIFIED |
| P54.2.2.4 | Comprimento ≥0; negativo = E5403; overflow = E0314 | §2.2.4 | PARTIAL | check.rs:2765 (E5403 literal); unit a_negative_array_length_is_e5403 | overflow de `N*stride` não é E0314 (ver P54.2.9.1) |
| P54.2.2.5 | `Array<T,0>` válido sem elementos/índice válido | §2.2.5 | OK | layout.rs:array_size_align n<=0→(0,align); unit a_zero_length_array_is_element_free | `.tn` ausente |
| P54.2.3.1 | Const args consomem avaliador existente; um único representante | §2.3.1 | OK | check.rs:lower_const_meta, const_ (const_generic.rs) ; T: const_size_value.tn, const_size_symbolic.tn | |
| P54.2.3.2 | Pipeline validar→avaliar→normalizar; não-const = E5407 | §2.3.2 | PARTIAL | check.rs:2622,2661,2677; unit a_non_constant_const_argument_is_e5407 | sem `.tn`; "target-dependent" não tratado |
| P54.2.3.3 | Concretos comparam por valor (`2+2`≡`4`) | §2.3.3 | OK | const_generic.rs:normalize; unit equal_normalized_constants_are_canonical | |
| P54.2.3.4 | Normalização limitada: `N+0`,`0+N`,`N*1`; sem reordenação; mismatch com nota do limite | §2.3.4 | PARTIAL | normalize (const_generic.rs:77-120); unit no_commutative_reordering_is_promised | **nota** "normalization limit" no diagnóstico de mismatch não existe (`rg normaliz` sem hit em mensagens); sem `.tn` |
| P54.2.3.5 | `MonoInstanceId = def + tipos + consts canônicas`; sem compartilhar layout/símbolo/drop/GC | §2.3.5 | OK | const_generic.rs instance key; T: fixed_array_const_instances.tn, const_generic_instances_are_distinct_*; call_name em mir/lower.rs usa `args.consts` | |
| P54.2.4.1 | Predicados `where N > 0` só gramática Phase 42; desconhecido nunca verdadeiro; checa pós-substituição | §2.4 | OK | T: tests/arrays/const_generic_predicate.tn; unit a_const_predicate_is_evaluated_after_substitution | caso predicado falso (rejeição) sem `.tn` |
| P54.2.5.1 | Inferência estrutural apenas; `N+1` vs `5` não resolve; E5406 | §2.5 | OK | check.rs:8395; unit an_omitted_const_argument_is_e5406, a_partial_explicit_list_reports_e3506_without_e5406 | sem `.tn` |
| P54.2.6.1 | Literal com contagem exata; senão E5404 | §2.6.1 | OK | check.rs:retarget_array_literal; unit an_array_literal_with_the_wrong_count_is_e5404; T: fixed_array_literal.tn (positivo) | sem `.tn` negativo |
| P54.2.6.2 | Avaliacao esquerda->direita; falha parcial destroi em ordem reversa | 2.6.2 | **OK** (rev 15, 2026-11-14: implementado; a premissa do rev 12 - "nenhuma saida nao abortiva no v1" - era falsa) | Medido: `try f() else return` e a forma de propagacao de residuo e compila como elemento numa funcao que retorna `Result<_, E>`, e um elemento que e bloco com `return`/`break`/`continue` tambem sai. Defeito: `[H(1), H(2), try fail() else return]` imprimia `7` (o prefixo vazava), e o mesmo valia para construtor de tupla/struct/enum e para argumento `move`. Conserto em `analyses/src/mir_drops.rs::consumed_value_locals`: operando de construtor de agregado e de lista de argumentos nao e transferencia incondicional, continua obrigacao com flag, e o `Move` no construtor limpa a flag no caminho que o alcanca (maquinaria do A16-14). `abort` continua `noreturn` e nao destroi nada. Fixtures `tests/arrays/fixed_array_partial_construction.tn` (`217`) e `aggregate_partial_construction.tn` (`172737`); unit `a_component_built_before_a_diverging_one_is_an_obligation`; sonda `probes/A54-16.tn` (`prints:7`) | gap G16/A54-16 |
| P54.2.6.3 | Repeticao `[value; N]`: avalia value 1x, exige Copyable, N==0 avalia | 2.6.3 | **OK** (2026-11-14: implementado; o diagnostico da exigencia `Copyable` e **E5411**, rev 16) | `ExprKind::ArrayRepeat` no parser (`a9827cd0`), checker `check/mod.rs` (contagem nao-const e **E5407**; elemento nao-`Copyable` e **E5411**, rev 16/A54-17), HIR/MIR (`Rvalue::ArrayRepeat`), backend LLVM; `tests/arrays/array_repeat.tn` executa (valor avaliado 1x em `N == 3`, `N == 0` e `N` const); `array_repeat_not_copyable_e5411.tn` (compile-fail) e `array_repeat_copyable_bound.tn` (`14`, `where T.Copyable`) |
| P54.2.6.4 | Literal heterogêneo inválido | §2.6.4 | UNTESTED | verificação ambiente de tipos | sem teste em arrays/ |
| P54.2.7.1 | `move` de array inteiro / projeções read/write não consomem | §2.7.1 | OK | T: fixed_array_access_ref.tn, fixed_array_element_read.tn | |
| P54.2.7.2 | Move de elemento: runtime-index = E5408; const-index só com `--partial-moves` | §2.7.2/§4 | DEVIATES | check.rs:reject_consuming_element_move rejeita **qualquer** índice sem flag; com `--partial-moves` const-index aceito (unit a_constant_index_element_move_is_accepted); T: element_move_rejected.tn, element_move_rejected_move.tn, element_move_copyable.tn | spec §2.7.2 abre dizendo "ou índice compile-time" e fecha dizendo "const-index rejeitado também" (rev 5); flag `--partial-moves` não está na spec |
| P54.2.7.3 | `NeedsDrop = N>0 ∧ T.NeedsDrop` | §2.7.3 | OK | unit array_drop_follows_the_element_and_length; T: fixed_array_drop.tn | |
| P54.2.7.4 | Ordem: construção crescente, destruição reversa, pula movidos | §2.7.3 | OK | T: tests/arrays/fixed_array_drop_order.tn (ambos backends) | |
| P54.2.7.5 | Propriedades estruturais (Copyable/Movable/TT/TS/FixedAddress/FixedAfterPin) | §2.7.4 | OK | unit `array_copyable_follows_the_element`, `array_relocation_follows_the_element`; `tests/parallel/thread_properties.tn`, `arc_thread_properties.tn`, `unique_ptr_thread_properties.tn`, `thread_bound_nominal_kinds.tn` (TT/TS), `tests/typepack/fixed_after_pin_fixed_component.tn`, `fixed_after_pin_slice.tn` e `tests/trusted/unpin_fixed_after_pin*.tn` (FixedAfterPin) | cobertura verificada em 2026-11-01 |
| P54.2.7.6 | GC: TypeDesc de elemento; `TN_GC_THRESHOLD=1` | §2.7.5 | OK | T: tests/arrays/fixed_array_gc.tn (`//@ run-env: TN_GC_THRESHOLD=1`) | aninhado/slice-elementos: UNVERIFIED |
| P54.2.8.1 | Bounds-check por padrao (runtime) | §2.8.1 | OK | `tests/arrays/bounds_check_runtime.tn` (`//@ runtime-fail`) + `codegen.rs::runtime_fail_fixtures_exit_nonzero` (a metade de execucao, nos dois backends) | cobertura verificada em 2026-11-01 |
| P54.2.8.2 | Índice constante fora de N = erro compile-time **após substituição**, incl. `0` com N=0; comprimento simbólico não erra na declaração | §2.8.2 | PARTIAL | check.rs:13575-13605 só índice **literal** inteiro e comprimento concreto; comprimento simbólico "deferred to monomorphization" mas nenhuma verificação pós-substituição encontrada (`rg "valid range"` = 1 hit) | const nomeada (`values[K]`), expressão (`2+2`) e instância N=0 caem em runtime bounds-check; unit a_constant_index_outside_the_fixed_length_is_e0301; sem `.tn` |
| P54.2.8.3 | Range projection → `Slice<T>`; sem coerção implícita | §2.8.3 | PARTIAL | check.rs:13567 (projeção); T: fixed_array_slice.tn | ausência de coerção implícita sem teste negativo |
| P54.2.8.4 | `len()` = constante N | §2.8.4 | OK | tables.rs:367; T: fixed_array_len.tn | |
| P54.2.9.1 | Layout `N*stride` com overflow rejeitado | §2.9.1 | DEVIATES | layout.rs:array_size_align usa `saturating_mul(n as u32)` | `n as u32` trunca (`[u8; 4294967296]` → tamanho 0) e saturação u32 não é diagnóstico (G1) |
| P54.2.9.2 | Array fixo em campo `@repr(C)` via CLayoutEligible | §2.9.2 | PARTIAL | ty/abi.rs:direct_compatible `Array` (Field); T: ffi-c translation.rs:fixed_array_field_and_nested_record | sem `.tn` 49A; ver audit phase-49 |
| P54.2.9.3 | Ambos backends lowering de arrays (aninhado, campos, param/ret ABI, símbolos const) | §2.9.3 | OK | T: fixed_array_abi.tn, fixed_array_nested.tn, fixed_array_field.tn, fixed_array_const_field.tn, fixed_array_of_structs.tn | `.expected` presentes |
| P54.2.10.1 | `when (N == 4)` estagiado, sem novo construto | §2.10.1 | OK | T: tests/arrays/const_generic_when.tn | |
| P54.2.10.2 | Resultado Layer B alimenta const-generic só se const legal | §2.10.2 | PARTIAL | `const N = Type.Size`; `meta function` via `const` nomeado (banner) | spelling direto em posição de tipo é "refinamento de gramática" registrado |
| P54.2.11.1 | `AlignedPtr<T,N>`: N potência de 2; ilegal = E5405 | §2.11 | OK | check.rs:2696; unit aligned_ptr_with_an_illegal_alignment_is_e5405, aligned_ptr_accepts_a_legal_alignment | sem `.tn`; spec §7 exige `AlignedPtr<T,1/2/8/16>` |
| P54.2.12.1 | vec/mat: generalizar só dimensão; regressão Phase 30 | §2.12 | UNVERIFIED | — | não auditado aqui |
| P54.3.1 | 54-B1 implementado 2026-11-20; 54-B2 bloqueado (P54-11) | §3 | OK | `OwnedSlice`/`Slice` distintos, `{ptr,len}`, drop do dono, conversao com loan e nivel 2 do no-GC implementados e cobertos (corpus 2239, `tests/no_gc`); 54-B2 (o literal ainda e o dono; `Array<T>` e biblioteca) segue P54-11 | 54-B2 (P54-11) |
| P54.4.1 | E5401 reservado, não emitido | §4 | OK | `rg "E5401"` em crates = 0 | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E5401 | reservado | — | — | OK (não emitido) |
| E5402 | §4 | check.rs:2611,2649 | unit check.rs:16405 | PARTIAL (só negativos) |
| E5403 | §4 | check.rs:2765 | unit check.rs:16393 | OK |
| E5404 | §4 | check.rs:4786 | unit check.rs:16160 | OK |
| E5405 | §4 | check.rs:2696 | unit check.rs:16209 | OK |
| E5406 | §4 | check.rs:8395 | unit check.rs:16339,16355 | OK |
| E5407 | §4 | check.rs:2622,2661,2677 | unit check.rs:16376 | OK |
| E5408 | §4 | check.rs:4840 | tests/arrays/element_move_rejected.tn, element_move_rejected_move.tn | OK |
| E0301 (índice const) | §4 reuso | check.rs:13598 | unit check.rs:16170 | PARTIAL |
| E3506/E4214/E0314/E4213 | §4 reuso | check.rs / resolve/lower.rs:1095 | tests/generics/explicit_type_args_arity.tn, meta/const_staging_bad.tn | OK |
| E0012 (partial move genérico) | banner | parser/expr.rs:175, stmt.rs:367 | tests/arrays/element_move_rejected_move.tn | OK |
| órfãos | — | nenhum E54xx fora de 5401–5408 | — | — |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| I1 const core implementado | verdadeira | const_generic.rs; unit tests |
| I2 construção/indexação/slicing/drop/GC landed | verdadeira exceto `[v; N]` | ver P54.2.6.3 |
| I3 metadata 54.9, backends 54.11/54.12 | verdadeira | fixed_array_*.tn |
| `AlignedPtr<T,N>` landed, fecha deferral Phase 40 | verdadeira | check.rs:2696 |
| E5408 landed para `let`/`return`; demais contextos por E0012 | parcialmente verificada | callers check.rs:4877,5479,6880,6891,6931,6972,11293,11553 (mais contextos que let/return) |
| const-index move atrás de `--partial-moves` | verdadeira (código) / ausente na spec | unit check.rs:16049 |
| drop-order reversa corrigida em ambos backends | verdadeira | fixed_array_drop_order.tn |
| symbolic-const-length camadas 1–4c "complete" | UNVERIFIED parcialmente | tests const_size_symbolic.tn, const_generic_extend.tn |
| `T.Size`/`T.Align` concreto e simbólico | verdadeira | tests/arrays/const_size_*.tn |
| `when (N == …)` landed | verdadeira | const_generic_when.tn |
| Phase 48 I3 consumer (extend, receiver patterns, `where N > 0`) landed | verdadeira (extend/predicate) | const_generic_extend.tn, const_generic_predicate.tn |
| "full regression (54.16) is green" | não verificável (não rodei suíte) | |
| 54.15 migração Phase 50/S2 pendente | verdadeira | `Array<T>` ainda lib separada |
| §6 coluna "State at rev 2" (I2–I5 "Not started") | STALE | histórico, spec marca |
| §7 "Increments I1–I4 landed" | verdadeira com ressalva `[v;N]` | |

## 4. Design ↔ spec

- Design (`typednative_phase_47_fixed_arrays…`, 2571 linhas) ainda contém o split stack/heap revogado (rev 3→4); spec rev 4 retira — ver audit do design.
- Spec §2.1.2 canoniza `Array<T,N>`; implementação só entende `[T;N]` → spec assume migração (54-B2) mas §2.1.2 se afirma como regra READY. Conflito interno spec: §2.1.2 vs §3 54-B2/§5 L2.
- Spec §2.7.2 primeira frase vs rev 5 §4 row: const-index move aceito vs rejeitado.
- OPEN/DEFERRED (atualizado 2026-11-20): **P54-09 especificado pela rev 17** (54-B1: `OwnedSlice`/`Slice` distintos, `{ptr,len}`, drop do dono, conversão com loan, nível 2 do no-GC); a implementação está pendente. **P54-11 segue aberto** (Phase 50/S2, 54-B2). O código atual ainda assume o literal→`Slice` e `Array<T>` como biblioteca distinta (`tests/layers/core_array*.tn`).
- **OPEN-54-B1-1 (aceito, registrado na Phase 54 §10):** `[T]` aloca por `tn_alloc`/`tn_alloc_desc` e não pela fachada `DefaultAllocator`; `String.new`/`with_capacity` e os donos de biblioteca usam a fachada. Um `@global_allocator` contador não observa literais `[T]`. Reabrir na primeira conversão `Array<T> -> [T]` ou quando o allocator global precisar observar literais `[T]`.
- P54-01..03 (grammar de predicados, consts assinados, bool/enum): deferred, sem código que aceite além do que o parser permite (ver P54.2.2.2: aceitação silenciosa de const `i32`).

## 5. Qualidade da spec (0/1/2)

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados concreto | 1 | `ConstTerm`/`MonoInstanceId` só prosa (existe em const_generic.rs, ausente da spec) |
| algoritmo por pass | 1 | pipeline §2.3.2 em prosa; ordem resolve→check→mono não dada |
| exemplo trabalhado | 1 | snippets isolados; nenhum fonte→HIR→MIR→C/LLVM |
| tabela de erros | 2 | completa e com regra de única-emissão |
| interfaces entre crates | 1 | `ty` ↔ `hir`/`mir` (const args em `GenericArgs`) só no banner |
| critérios de aceite objetivos | 1 | §7 lista cobertura mas não mapeia regra→teste; "gates A–J" fora da spec |

## 6. Gaps candidatos

| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| G1 `array_size_align`: `saturating_mul(n as u32)` — comprimentos ≥2^32 viram tamanho 0 / saturam, sem E0314 | impl-defect | P54.2.9.1, P54.2.2.4 | **alta** (miscompilação silenciosa) | ty/layout.rs |
| G2 `Array<T, N>` (spelling canônico) não aceito; `[T;N]` única grafia | spec-defect / impl-defect | P54.2.1.2 | média | resolve/ty, Phase 1/3/42 hooks |
| G3 `[value; N]` **corrigido 2026-11-14**: implementado (`ExprKind::ArrayRepeat`, parser `a9827cd0`); contagem nao-const e **E5407**; `tests/arrays/array_repeat.tn` executa (N == 0 incluido). A exigencia `Copyable` e **E5411** desde a rev 16 (G17, A54-17) | impl-defect | P54.2.6.3 | - | parser/ty/hir (resolvido) |
| G4 Índice constante OOB só para literal inteiro e comprimento concreto; nada após substituição | impl-defect | P54.2.8.2 | média (cai em runtime, sem UB) | ty/mir |
| G5 Const arg com tipo declarado ≠ usize aceito (`const K: i32`) | impl-defect | P54.2.2.2 | média (aceita silenciosamente) | ty/check.rs const_expr_value |
| G6 Nenhum `.tn` compile-fail para E5402–E5407, E5404, E5405, E0301-const | test-missing | §4 | média | tests/arrays |
| G7 Nota "normalization limit" ausente no mismatch | impl-defect | P54.2.3.4 | baixa | ty/check.rs |
| G8 Spec §2.7.2 incoerente e flag `--partial-moves` fora da spec | spec-defect | P54.2.7.2 | baixa | spec |
| G9 Construção parcial reversa, bounds runtime, ThreadTransferable/FixedAfterPin sem teste | test-missing | P54.2.6.2, 2.8.1, 2.7.5 | baixa | tests/arrays |
| G10 usize pelo alvo/HOST-TARGET sem verificação | impl-defect/UNVERIFIED | P54.2.2.3 | baixa | ty |
| G19 A54-19: `function repeated<const N: usize>(): [u64; N] { let words: [u64; N] = [7; N]; return words; }` rejeita a contagem simbolica com E5407 antes da especializacao, mesmo chamada como `repeated<2>()`. Reproduzido por `reports/ecs-implementation/tn-final.exe` e `reports/fixed-array-stack/tn-final.exe` em 2026-11-25; nao e regressao da colocacao na stack. A cobertura nativa da Phase 15 rev 6 usa comprimentos concretos; nao se afirma resolver esta repeticao generica | impl-defect | P54.2.2.1, P54.2.6.3 | media | ty/check (contagem da repeticao); sonda `probes/A54-19.tn` (check only) |
| G12 Condition 3: a copy of an owned view local is a new root (`let c = buffer` of a `write` local, then a write of `buffer` while `c` lives, is accepted; MIR lowers the copy as `Operand::Move`, so the transfer takes the ownership-transfer branch) | impl-defect | P54.2.1.5a(3) | **alta** (solidez) | analyses/view_roots.rs, analyses/mir_access.rs |
| G13 Condition 6: a closure captures a `read` copy of a view and writes the owner in the same body; the capture is not a live read access of the owner, so the write is accepted (the inline form is E1101) | impl-defect | P54.2.1.5a(6) | **alta** (solidez) | analyses/mir_access.rs (closure capture access) |
| G14 Condition 6 residue (A54-13): a closure stored in an aggregate/field and called through that place (or passed to a function that calls it) does not extend the captured view's region — `extend_captured_view_regions` has no `CallClosure` target for the creating local, so the owner write between the store and the call is accepted | impl-defect | P54.2.1.5a(6) | **alta** (solidez) | analyses/mir_access.rs (`extend_captured_view_regions`; `closure_call_targets` cannot follow a field load) |
| G15 Movimento consumidor de elemento não-`Copyable` por índice constante é aceito sob `--partial-moves` (`let move s = a[0]` de `[string; 2]`, `ty/check.rs` `moved_constant_index`); a spec (rev 7, §2.7 item 2) recusa essa forma com E5408 "whatever the index". A execução já é correta desde A16-09 (flag por índice, §2.7 item 3). Decisão de dono: recusar (E5408) ou emendar a spec | spec-defect / impl-defect | P54.2.7.2 | média | ty/check.rs, dono da fase 54
| G16 A falha no meio da construcao de um agregado nao destroi os componentes ja construidos | impl-defect | P54.2.6.2 | - | **corrigido 2026-11-14 por implementacao (spec rev 15, A54-16)**: a premissa da decisao de escopo de 2026-11-02 era falsa - `try f() else return` compila como elemento numa funcao `Result<_, E>`, e um elemento que e bloco com `return`/`break`/`continue` tambem sai. `consumed_value_locals` deixou de tratar operando de construtor/lista de argumentos como transferencia incondicional; ele fica obrigacao com flag, limpa pelo `Move` no construtor. Fixture `fixed_array_partial_construction.tn` (`217`), `aggregate_partial_construction.tn` (`172737`), sondas A54-16/A50-owning-storage-08 |
| G17 A repeticao `[H(1); N]` de um elemento que precisa de drop era rejeitada como **E2510** ("cannot move out of a borrowed binding"), nao pela regra `Copyable`, e a ancora era **1:1** | impl-defect | P54.2.6.3 | media | **corrigido 2026-11-14 (spec rev 16, A54-17)**: codigo dedicado **E5411** no checker, ancorado no operando e nomeando o tipo. A sonda `probes/A54-17.tn` passa a esperar `rejects:E5411` |
| G18 Um corpo generico `function fill<T>(x: T): [T; 3] { return [x; 3]; }` sem `where T.Copyable` aceitava a repeticao: `fill(H(1))` construia tres elementos de um valor unico (clone oculto) e o valor era dropado tres vezes | impl-defect | P54.2.6.3 | alta (clone oculto e drop duplo) | **corrigido 2026-11-14 (spec rev 16, A54-18)**: um parametro nu e aceito so quando a `where` da declaracao exige `T.Copyable` (o corpo e checado uma vez, antes da substituicao); a instanciacao com um tipo nao-`Copyable` falha na chamada com **E4201**. Sonda `probes/A54-18.tn` (`accepts` no defeito, `rejects:E5411` depois) |
| G11 `Slice` unificado (OwnedSlice interned como Slice): **corrigido 2026-11-20 (54-B1 implementado, fase 54 rev 17)**. `TyKind::OwnedSlice` e `TyKind::Slice` sao identidades distintas; o literal `[i32]` e dono, nao-`Copyable` e `NeedsDrop`, e a view `Slice<T>` nao tem drop glue e e move-only (o modelo `Copyable`/E1101-E1102 e G12-G14). A copia do dono e **E0801** e a view de um literal que escapa e **E5410**. Sonda A54-11 (`accepts` -> `rejects:E0801`); fixtures/corpus 2239/`tests/no_gc` verdes | impl-defect | P54.2.9.1 | - | ty/cx.rs, 54-B1 (resolvido) |

### Diferidos (planejados)

Fora da contagem de gaps. Mover para cá, em vez de apagar, mantém os ids estáveis
(o id vem do rótulo `G<n>` da linha, não da posição).

| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|

**Bloqueio (atualizado 2026-11-20):** **54-B1 esta implementado** (fase 54 rev 17; evidencia em `docs/ledger/closed.tsv` A54-11 e na sonda `probes/A54-11.tn`). **54-B2 segue bloqueado** (a migracao da fonte `Array<T>` e o alias `Array<T,N>`, P54-11, dependem da Phase 50/S2). A liberacao real do bloco so roda no runtime `TN_NO_GC` (Phase 16 rev 15/§11.6); no runtime coletor `tn_dealloc` continua nop.

## 7. Dados de conversão v2

- **Mover para `docs/status/phase-54.md`**: banner inteiro (linhas 3–4), §6 coluna "State at rev 2", parágrafo "Carried caveats" (§6), §7 primeiro parágrafo ("Increments I1–I4 are landed…"), §0 notas de rev 3/4.
- **Mapa de código (não-OK)**: P54.2.6.3 → parser/expr.rs:503 (LBracket) + ast `ExprKind::Array` + check.rs:retarget_array_literal + hir/lower + mir; P54.2.9.1 → ty/layout.rs:array_size_align (assinatura `(u32,u32,i64)`; precisa Result/diagnóstico); P54.2.8.2 → check.rs:13575 + monomorphização (hir/mir) para N simbólico; P54.2.1.2 → resolve/lower.rs:TypeRefKind::Array + `Array` nominal de `alloc.array`; P54.2.2.2 → check.rs:const_expr_value (usar `ConstVal` tipada).
- **Exemplo trabalhado sugerido**: `tests/arrays/const_generic_extend.tn` (parse→resolve→ty→mir→C/LLVM com `.expected`) ou `fixed_array_generic_fn.tn`.
- **Incógnitas**: a representação de `Slice<T>` foi especificada na rev 17 (P54-09; implementação pendente); como `Array<T,N>` e `Array<T>` coexistem sob um nome; semântica `usize` target-dependente em const eval.
