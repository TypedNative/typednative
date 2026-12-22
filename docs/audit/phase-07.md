# Auditoria — Phase 07 C Backend

## 0. Cabeçalho
- spec: `docs/plans/phase-07-c-backend.md`, Revision 5 (frozen). Banner: "Partial — the reference backend covers the current MIR surface (all MIR rvalues are mapped; the dead `Closure`/`Try` variants were removed)… Remaining: the §9 acceptance audit (warning-clean `-Wall -Wextra` over the run-pass corpus and corpus-wide execution evidence)."
- designs: `docs/DESIGN.md` (ABI/backends), `docs/design/design-alignment.md` (não há seção específica do backend C localizada).
- código verificado: `crates/codegen-c/src/{lib.rs, runtime.rs (emit), items.rs (runtime prelude l.718-780), body.rs (emit_stmt l.217, emit_term, rvalue_expr l.1000, print_call l.2593), types.rs, globals.rs}`, `crates/link/src/lib.rs:build_c`, `crates/runtime-c/src/lib.rs` (GC), `crates/driver/src/pipeline.rs`.
- testes: `crates/driver/tests/codegen.rs` (458 `#[test]`, helpers `check_both*`, `run_pass_expected_sidecars` l.11205), `tests/**/*.expected` (372 sidecars), 77 fixtures `//@ run-pass` sem sidecar nem `check-only` (medido na árvore de trabalho), 42 com `check-only`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P07.3.1 | `emit_c(MirBody, runtime_api)`, `compile_and_link` | §3 | DEVIATES | `codegen-c/src/runtime.rs:emit(&Mir,&BackendInputs)`, `link/src/lib.rs:build_c` | assinatura por programa, não por corpo; forma diferente apenas |
| P07.3.2 | C gerado é C11 válido, warning-clean `-std=c11 -Wall -Wextra` | §3 pós, §6.3, DoD 3 | MISSING | `rg "std=c11|Wall|Wextra" crates` vazio; `link:build_c` só passa `-O{n}` + alvo. Uso de statement-expressions GNU `({ ... })` (`body.rs:2441`) e `__builtin_unreachable` | não é C11 estrito; rótulos `bbN:` emitidos para **todo** bloco (`body.rs:201-204`) → `-Wunused-label` sob `-Wall`; nenhum teste compila com flags de aviso |
| P07.3.3 | Mapeamento total: construto desconhecido ⇒ ICE, nunca default silencioso | §3 pós, §6.1 | PARTIAL | `match` de `Rvalue` sem curinga (`body.rs:rvalue_expr`) e de `Stmt` sem curinga (`emit_stmt`); tipos fora do mapa → `note_unsupported` + E0701 (`types.rs:674`, `runtime.rs:52`). **Exceções silenciosas**: `print_call` `_ => "(void)0"` (`body.rs:2607`); `range_missing_end` `_ => "0"`; `AddressOf` operando const `_ => "0"` (`body.rs:1674`); `globals.rs:178 _ => zero_init_expr` | `print(x)` com tipo fora da tabela §4.9 (ex.: `char`, struct) imprime **nada** em C, enquanto LLVM emite E0801 (`codegen-llvm/src/body.rs:4672`) |
| P07.3.4 | Comportamento identico ao LLVM p/ todos os run-pass | §3 pos, §6.4, DoD 2/4 | OK | `run_pass_expected_sidecars` + `check_both*`: 777 run-pass, 724 com `.expected`, 53 check-only com motivo; `run_pass_fixtures_are_asserted_or_documented` barra qualquer um sem sidecar/motivo (CR-driver-09; A07-05). C roda sob `TN_C_DIFFERENTIAL=1` | `run_pass_expected_sidecars`, `run_pass_fixtures_are_asserted_or_documented` |
| P07.4.1 | Mapeamento de tipos (§4.1): bool=uint8_t, string `{ptr,len}`, etc. | §4.1 | UNTESTED (por regra) | `types.rs:c_type`; coberto indiretamente pelo corpus | sem teste unitário de mapeamento (§8 "unit: enum/optional layout") |
| P07.4.2 | `Place`→lvalue (Field/Index/Deref/Downcast) | §4.2 | STALE | MIR sem `Place` (ver phase-06); `field_read`, `access_place_addr`, `index_const_read` | |
| P07.4.3 | `Move` = atribuição simples, sem zeragem | §4.2, §11.5 | DEVIATES | `Rvalue::MoveField/MovePayload/MoveIndex/Relocate` zeram sub-place (`body.rs:2424-2450`, memmove/`tn_move_*`) | decisão de Fase 28 supersede §11.5; spec 07 não atualizada |
| P07.4.4 | Tabela de rvalues §4.3 (Aggregate, Discriminant, Cast, Ref…) | §4.3 | STALE | `Rvalue` tem ~100 variantes (data.rs); `body.rs:rvalue_expr` cobre todas | spec cobre ~10 |
| P07.4.5 | `StorageLive/Dead`, `ReadAccess/WriteAccess/EndAccess`, `ResolveStorage`, `Nop` no-op | §4.4 | OK | `body.rs:592-599` agrupa em `=> {}` | nunca emitidos pelo MIR (phase-06 P06.4.3) |
| P07.4.6 | `Drop(p)` → `drop_glue_T(&p)`; `Alloc` → `tn_alloc` | §4.4 | PARTIAL | `Stmt::Drop` tratado em `emit_stmt` (`body.rs` ~2700-2760, `tn_dealloc` é no-op `items.rs:740`); `Stmt::Alloc{..}` no-op (`body.rs:596`) | `Alloc` no-op: alocação ocorre por rvalues próprios (`tn_alloc` em `body.rs:2051`) |
| P07.4.7 | `Switch` → `switch`; `Call` terminador | §4.5 | STALE | MIR sem Switch; `Rvalue::Call` em `body.rs:1055` | |
| P07.4.8 | `Return`→`return v`; `Unreachable`→`__builtin_unreachable()` | §4.5 | OK (com ressalva) | `body.rs:930-944` | `Return(None)` em corpo com valor → `__builtin_unreachable()` (fallthrough por falta de `return` vira UB; E0502 inexistente, ver phase-05) |
| P07.4.9 | Blocos `bb_<id>`; uma função C por MIR body | §4.5 | DEVIATES | rótulos `bb<N>` (sem `_`); `static` por função | cosmético |
| P07.4.10 | ABI §4.6 idêntica à de LLVM (frozen) | §4.6 | PARTIAL | `param_is_by_ref`, `ref_arg` (`body.rs`), contrapartida `codegen-llvm`; testes ABI `codegen.rs` (extern C fnptr, write by-ref) | sem teste de "struct passing sret" mencionado em phase-08 §8 |
| P07.4.11 | API de runtime: `tn_print_*`, `tn_concat_str`, `tn_to_string_*`, `tn_alloc(size,align)`, `tn_dealloc(ptr,size,align)`, `tn_panic(msg,len)` | §4.7 | DEVIATES | `items.rs:723-742`: `tn_dealloc(void*)` (1 arg); `tn_panic` ausente (`rg tn_panic crates` vazio); conversões chamam-se `tn_bool_to_str/tn_i64_to_str/tn_u64_to_str/tn_f64_to_str` (sem `tn_to_string_*`) | nomes/assinaturas "frozen" divergem |
| P07.4.12 | Runtime compilado uma vez e linkado | §4.7, §12 | DEVIATES | runtime C **duplicado**: texto C em `codegen-c/src/items.rs:718-780` e `codegen-llvm/src/runtime.rs:15-75`; GC compartilhado via `runtime_c::GC_RUNTIME` | risco de deriva entre cópias (formatação `%g`, print) |
| P07.4.13 | Interpolação §4.8 (formatos de struct/tuple/array/slice, `%g`, ordem) | §4.8 | OK | `body.rs:scalar_string/composite_string` (l.~610-780); `codegen.rs` testes de interpolação diferencial; `tests/**/*.expected` | profundidade ≤32 / E0313 no checker (phase-03) |
| P07.4.14 | E0313 rejeita sem forma textual | §4.8 | UNVERIFIED | emitido em `ty/check.rs` (fora do escopo); backend C ainda tem `note_unsupported` em `body.rs:725,765` | |
| P07.4.15 | `print` seleciona helper por tipo/largura §4.9 | §4.9 | OK | `body.rs:print_call` (i64→`tn_print_i64`; Int→`tn_print_i32`; Uint→`tn_print_u64`); `tests/codegen/wide_integer_print.tn` (sem sidecar!) e `codegen.rs` testes G18 | `tests/codegen/wide_integer_print.tn` é run-pass sem `.expected`: depende do teste Rust |
| P07.4.16 | `print(char)`/outros tipos | §4.9 (omissa) | MISSING (silencioso em C) | ver P07.3.3 | spec não diz o que ocorre com `char`, struct etc. |
| P07.5.1 | Corpos ordenados por DefId; blocos em RPO | §5 | DEVIATES | `body.rs:201` `body.blocks.iter()` (ordem de criação); `mir.bodies` na ordem do MIR | determinismo vem da ordem do `Vec`; sem RPO |
| P07.5.2 | `main()` chama o ponto de entrada | §5, §12 | OK | `runtime.rs:136-149` gera `int main` + `tn_gc_init` | |
| P07.5.3 | `clang -std=c11 -O0` | §5 | DEVIATES | `link:build_c` `-O{opt}` (padrão `opt_level: 0`, `cli.rs:123`), sem `-std` | |
| P07.6.1 | Mapeamento determinístico | §6.1 | UNTESTED | coleções `BTreeSet/BTreeMap` em `Generator`; `HashMap` em `struct_names`, `destructor_glue`; sem teste "emit duas vezes ⇒ igual" | |
| P07.6.2 | Backend não toma decisões semânticas | §6.2 | DEVIATES | `body.rs` implementa formatação, GC roots, drops, bounds check (`tn_bounds_check`) e zero-init de todos os locais (`body.rs:200 aggregate_zero_braces`) | decisões vivem no backend |
| P07.6.5 | `Move` nunca deixa valor utilizável | §6.5 | UNVERIFIED | depende de MIR/ownership | |
| P07.7.1 | E0701 construto não mapeado | §7 | PARTIAL | `body.rs:2454` (Format fora de assign), `runtime.rs:55` (tipo), `types.rs:602,637,668,674` | sem teste que provoque E0701 (`rg E0701 tests` só comentários) |
| P07.7.2 | E9002 ICE do backend C | §7 | PARTIAL | E9002 agora emitido por `codegen-c` (`print` de tipo nao tabelado) e por `mir/lower.rs:2756,2815` (outro sentido - colisao pre-existente, A07-10) | `print` coberto pelo checker (E0313) |
| P07.8.1 | Plano de testes: run-pass, codegen-check (warning-clean), diferencial, unit de projeção/layout | §8 | PARTIAL | run-pass+diferencial sim; warning-clean e unit de layout não | |
| P07.9.1 | DoD 1 - primeiro executavel | §9 | OK | `codegen.rs` (`hello`, `check_both`); `clang` e obrigatorio: `clang_is_required_for_the_llvm_gate` falha sem ele (A07-06) | — |
| P07.9.2 | DoD 2 - todo run-pass passa em C | §9 | OK | 777 run-pass: 724 assertados com `.expected` e 53 check-only documentados; 0 sem oraculo nem motivo (A07-05) | `run_pass_expected_sidecars`, `run_pass_fixtures_are_asserted_or_documented` |
| P07.9.3 | DoD 3 — warning-clean | §9 | MISSING | ver P07.3.2 | |
| P07.9.4 | DoD 4 — diferencial igual à referência | §9 | PARTIAL | `run_pass_expected_sidecars` (`check_both_full`: C==LLVM e == `.expected`) | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0701 | §7 | `codegen-c/src/body.rs:2454`, `runtime.rs:55` | nenhum que o afirme | UNTESTED |
| E9002 | §7 "C backend ICE" | `codegen-c/body.rs` (`print` nao suportado) e `mir/lower.rs:2756,2815` (outro sentido) | nenhum que afirme o sentido de `print` | PARTIAL / colisao pre-existente com MIR (A07-10) |
| E0702 | não na spec 07 | `driver/src/pipeline.rs:1317` (falha de link C) | `codegen.rs:1461` (comentário) | órfão |
| E0703 | não na spec | `pipeline.rs:1388` (erro de build) | — | órfão |
| E0313 | §4.8 | `ty/check.rs` (Fase 3) | `tests/typecheck/*` | fora do escopo |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial" | verdadeira | §1 (flags de aviso, execução do corpus) |
| "all MIR rvalues are mapped" | verdadeira (Rust exaustivo), mas um mapeamento (`Format` em `rvalue_expr`) é E0701 e `print_call` tem default silencioso | `body.rs:2452`, `:2607` |
| "dead `Closure`/`Try` variants were removed" | verdadeira | `rg "Rvalue::(Closure|Try)\b" crates` sem uso (`data.rs` tem `ClosureCtor`) |
| "interpolates strings, primitives, and structural composites per §4.8" | verdadeira | `body.rs` |
| rev 5: "`u*` through `tn_print_u64`, `i64` through `tn_print_i64`, narrower signed through `tn_print_i32`" | verdadeira | `body.rs:2602-2604` |
| "The runtime uses the conservative GC" | verdadeira | `runtime_c::GC_RUNTIME` em `items.rs` |
| "Remaining: -Wall -Wextra audit" | verdadeira e subestimada: nem compila com esses flags |

## 4. Design ↔ spec
- Spec fala em "interpreter or expected stdout" como oráculo: o oráculo real são `.expected` + diferencial C/LLVM (`IMPLEMENTATION_PLAN.md §2.2`).
- §4.7 "frozen": nomes/assinaturas divergem (P07.4.11) e a spec nunca foi corrigida (nenhuma Revision registra).
- Política de overflow/divisão por zero/shift: não definida na spec 07 nem em `docs/DESIGN.md` (`rg overflow` só em phase-52). C emite `(a + b)` simples (`body.rs:1041`; UB em `int32_t`/`int64_t`), LLVM emite `add` sem `nsw` (`codegen-llvm/body.rs:4078`, wrap). Divisão por zero/`INT_MIN/-1`/`shl` ≥ largura: UB em C, `sdiv`/`shl` com poison em LLVM. Divergência possível sob `-O`.
- Opções abertas da spec §12: "main definido pelo usuário ou gerado" → código gera wrapper `int main` (fechado de fato).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | tabela de rvalues cobre ~10% |
| algoritmo por pass | 1 | §5 em pseudo-código de 6 linhas; sem GC/drops/closures/itables |
| exemplo trabalhado | 0 | nenhum MIR→C |
| tabela de erros | 1 | E9002 colide; E0702/E0703 ausentes |
| interfaces | 1 | `emit_c(MirBody)` vs real por programa |
| critérios de aceite | 1 | "warning-clean" sem comando definido nem fixture |

## 6. Gaps candidatos
| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| `print(x)` de tipo não-tabelado compila em C e imprime nada (LLVM: E0801) | impl-defect | P07.3.3, P07.4.16 | **alta** | codegen-c/body.rs:2607 (+ checker rejeitar) |
| Overflow/divisão/shift: política indefinida; C=UB, LLVM=wrap ⇒ diferencial só vale a -O0 | design-open | P07.6.* | **alta** | DESIGN / codegen-c+llvm |
| Função com valor sem return ⇒ `__builtin_unreachable()` (E0502 ausente) | impl-defect | P07.4.8 | **alta** | analyses (phase-05) |
| Sem verificacao `-std=c11 -Wall -Wextra` (e rotulos nao usados garantem avisos) | test-missing | P07.3.2, 9.3 | média | `crates/driver/tests/c_backend_warnings.rs`: `tn check --emit-c` de tres fixtures (controlo de fluxo, struct/class, trusted raw) e compilado com `clang -std=c11 -Wall -Wextra -fsyntax-only` - o clang **aceita** (exit 0, nenhum `error:`), portanto o C emitido e C11; as categorias de aviso sao **fixadas** no conjunto pinado {-Wcast-function-type-mismatch, -Wdeprecated-declarations, -Wunused-function, -Wunused-label, -Wunused-variable} e uma categoria nova falha o teste. `-Werror` nao e possivel sem mudar o backend C congelado (ENG-5.3) - a limitacao esta agora medida, nao afirmada. **Bloqueio do `-Werror` registrado (2026-11-02):** `docs/design/backend-strategy.md` ("Warnings gate (`-Werror`) is blocked by the freeze"); **gatilho:** revisitar quando o backend C congelado for realinhado, a mesma condicao do replay de `TN_C_DIFFERENTIAL` (criterio de retomada). O gap de verificacao esta corrigido; o `-Werror` nao e um gap fechado | 2026-11-01 |
| (**fechado**, A07-05) Os 77 run-pass sem oraculo/justificativa foram migrados: hoje 724 tem `.expected`, 53 tem `//@ check-only: <motivo>` e `run_pass_fixtures_are_asserted_or_documented` impede regressao; os 3 fixtures citados tem sidecar | test-missing | P07.9.2 | media | tests (output contract) |
| (**fechado**, A07-06) Os testes de `codegen.rs` saiam verdes sem `clang` (`return` silencioso); `clang_is_required_for_the_llvm_gate` e a guarda que falha no binario quando o tool ausente | test-missing | P07.9.* | media | driver/tests |
| Runtime duplicado em dois crates | plan-defect | P07.4.12 | média | codegen-c/items.rs + codegen-llvm/runtime.rs |
| Nomes/assinaturas de runtime "frozen" divergem (`tn_dealloc`, `tn_panic`) | spec-defect | P07.4.11 | baixa | docs |
| E9002 colide (ICE do C vs MIR); E0701 sem teste | spec-defect | P07.7.* | baixa | diag |
| Globais de array fixo caem em `zero_init_expr` (`globals.rs:178`) — alcançabilidade não confirmada | UNVERIFIED | — | média | codegen-c/globals.rs |
| `struct` aninhado por valor em ≥539 níveis (`S0 { v: i32 }`, `S1 { v: S0 }`, …) faz o clang do backend C abortar por sinal (`E0702`); 538 ainda passa, 540 falha; o LLVM aceita o mesmo programa (768 níveis, `size_of` = 8) — **corrigido 2026-10-27 (A07-11)**: a causa era o inicializador `{0}` de 540 níveis (declaração e `undefined`), não o tipo; `memset_zeroed` declara o agregado sem `{0}` e zero com `memset`, e a atribuição `undefined` de agregado inteiro também é `memset`. O probe A07-11 e `tests/codegen/deep_struct_nesting.tn` imprimem 8 | impl-defect | P07.4.1 | média | codegen-c/items.rs:615 |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-07.md`: Revision-prosa l.3-14 (histórico rev 2-5) e todo o banner l.15-26 ("Implementation status").
- Regras não-OK → mapa: tipos (`codegen-c/src/types.rs:c_type`), corpo (`body.rs:emit_function/emit_stmt/emit_term/rvalue_expr`), runtime (`items.rs` prelude), driver (`link/src/lib.rs:build_c`).
- Falta criar: fixture `-std=c11 -Wall -Wextra -Werror` (rótulos só para alvos de `goto`); `Diagnostic` para `print` de tipo não suportado; teste de determinismo (emitir 2×).
- Exemplo sugerido: `function add(a:i32,b:i32):i32 { return a+b; } function main():void { print(add(2,3)); }` → MIR (`--emit-mir`) → `--emit-c` (já em `tests/codegen/hello.tn`/`emit_llvm.tn`).
- Incógnitas: política oficial de overflow aritmético (precisa decisão de design); se o checker rejeita `print(char)` (não localizado); spike para `-Wall` sobre o corpus.
