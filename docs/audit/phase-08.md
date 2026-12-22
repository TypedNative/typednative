# Auditoria — Phase 08 LLVM Backend

## 0. Cabeçalho
- spec: `docs/plans/phase-08-llvm-backend.md`, Revision 6 (frozen). Banner: "Partial — implemented as textual LLVM IR compiled by clang 22 (the host has LLVM 22, not the planned LLVM 18 + `inkwell`)… Remaining: corpus-wide run-pass **execution** evidence for §9.2–9.3 …"
- designs: `docs/DESIGN.md`; `docs/llvm.txt` (LangRef 22.1.0) para atributos `memory(...)`, `nounwind`, `nosync`, `willreturn`, `norecurse`.
- código verificado: `crates/codegen-llvm/src/{lib.rs, runtime.rs (emit l.160+, runtime C l.15-75), body.rs (emit_body l.6, emit_stmt l.540, terminators l.962, emit_print l.4615, binary l.4070), types.rs, globals.rs, items.rs, debug.rs}`, `crates/link/src/lib.rs:build_llvm`.
- testes: `crates/driver/tests/codegen.rs` (458 `#[test]`; fns `llvm_*` l.5034, 8482, 8582, 8612, 8645, 8689), `tests/**/*.expected` (372), restante igual a phase-07.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P08.3.1 | `emit_llvm_text`, `compile_ir`, link por `clang` | §3 | OK | `codegen-llvm/src/runtime.rs:emit`, `link:build_llvm` | |
| P08.3.2 | Modulo bem formado, verificado por `clang`/`opt -verify` | §3 pos, §6.1 | OK | `clang` verifica cada build; `crates/driver/tests/llvm_verify.rs` varre o corpus (`opt -passes=verify`): 782 fixtures verificadas, 828 puladas (compile-fail/arvore) - A08-05 | `corpus_ir_passes_opt_verify` |
| P08.3.3 | Símbolos externos = API de runtime ou externs declarados | §3 pós | UNTESTED | declares em `codegen-llvm/src/items.rs:20-40`, `runtime.rs` | sem teste |
| P08.4.1 | Layout §4 (string `{ptr,i64}`, Slice, Array `[N x T]`, Enum tag+payload, Optional, Result, Range) | §4 | OK (com desvios) | `types.rs:llvm_type`: `Result` = `{ i1, payload, payload }` (`types.rs:~715`) em vez de `{i32 tag, union}`; Optional presença i1 | spec §4 desatualizada; paridade com C via diferencial |
| P08.4.2 | Layout computado por **uma** função compartilhada | §4, §6.3 | OK | `ty::size_align(tables,cx,ty)` usado em ambos (`codegen-llvm/body.rs:1180`, `codegen-c/body.rs:1676`) | cada backend ainda mantém seu próprio mapeamento de tipo |
| P08.4.3 | ABI §4.1 idêntica à de C (by value Copy; ponteiro p/ non-copy/write; sret) | §4.1 | PARTIAL | `is_indirect_param`, `ref_arg`; testes `codegen.rs` (extern C fnptr, write by-ref) | sem teste de sret/struct grande por valor (§8 "abi") |
| P08.5.1 | Cabeçalho do módulo, triple, `--target-triple` | §5.1 | OK | `runtime.rs:166-180` (`x86_64-pc-windows-msvc` default) | testes de target em `codegen.rs` (`llvm_target_cpu_native...`) |
| P08.5.2 | Locais: um `alloca` por local, no bloco de entrada | §5.2, §6.4 | OK | `body.rs:83-154` (hoist de allocas) | `codegen.rs:llvm_explicitly_aligned_local_load_store` |
| P08.5.2b | Blocos em RPO | §5.2 | OK | `body.rs::block_rpo` (DFS pos-ordem iterativo, reverso; inalcancaveis ao fim) e a emissao itera essa ordem; `rpo_tests` (diamante, laco, inalcancaveis) | — |
| P08.5.3 | Places: Field/Index/Deref/Downcast | §5.3 | STALE | MIR sem `Place` (phase-06) | |
| P08.5.3b | Alinhamento provado: packed ⇒ `align 1`; globais com `align A` | §5.3 rev5 | OK | `codegen.rs:llvm_packed_field_access_claims_align_1` (l.8612), `llvm_globals_carry_explicit_alignment` (l.8645), `llvm_explicitly_aligned_local_load_store` | remanescentes (glue packed, `@align` global) declarados DEFERRED na spec; diagnóstico para a forma aceita? não verificado |
| P08.5.3c | `alias.scope`/`noalias`/TBAA **não** emitidos | §5.3 | UNTESTED | `rg -i "noalias|tbaa|alias.scope" crates/codegen-llvm/src` vazio (regra cumprida); sem teste negativo | |
| P08.5.4 | Rvalues §5.4 (Use, Binary, Aggregate por insertvalue, Cast…) | §5.4 | STALE | `Rvalue` ~100 variantes; `body.rs:rvalue` | |
| P08.5.4b | Aritmética inteira: sem coerções implícitas | §5.4 | PARTIAL | `body.rs:4077` `add/sub/mul/shl` sem `nsw`/`nuw`; `sdiv/udiv/srem` sem guarda | divisão por zero e `shl` ≥ largura são UB/poison; política indefinida (ver phase-07 §4) |
| P08.5.5 | `StorageLive/Dead` → `llvm.lifetime.*` | §5.5 | UNTESTED/inerte | `body.rs:540-546,emit_lifetime` l.1039; MIR nunca produz `StorageLive` (phase-06 P06.4.3) | código morto na prática |
| P08.5.5b | `Drop`/`Alloc`/`ResolveStorage` | §5.5 | PARTIAL | `Stmt::Alloc` no-op (`body.rs:549`); drops por glue (`emit_drop_value` l.4680+) | |
| P08.5.6 | Terminadores Goto/Switch/Call/Return/Unreachable | §5.6 | DEVIATES | só `Branch/Goto/Return/Unreachable` (`body.rs:962`); Call = rvalue | |
| P08.5.6b | `Return(None)` em corpo com valor | §5.6 (omissa) | DEVIATES | `body.rs:996-1005`: emite `unreachable` | ver phase-05 E0502 |
| P08.5.7 | Chamadas diretas/indiretas, runtime `extern "C"` | §5.7 | OK | `Rvalue::Call/CallClosure/VirtualCall/InterfaceCall` | diferencial |
| P08.5.8 | Debug info mínima: CU `LineTablesOnly`, `DISubprogram` por corpo, `DILocation` por bloco, sempre ligada; sintéticos sem `!dbg` | §5.8 | OK | `codegen-llvm/src/debug.rs:60`; `codegen.rs:llvm_emit_llvm_carries_debug_line_tables` (l.8689) afirma CU, SP, Loc, flag, `!dbg` em define, `main` sintético sem dbg, `opt -verify` | ligação ao linker (CodeView) não testada |
| P08.5.8b | Âncora de bloco: span de call → `read_spans` → def | §5.8 | UNTESTED | `debug.rs`; teste só checa presença | |
| P08.5.9 | `clang stem.ll runtime.c -Wno-override-module -O{n}` | §5.9 | OK | `link/src/lib.rs:332-337` | |
| P08.5.10 | Interpolação byte-idêntica a C | §5.10 | OK | `body.rs:1472` etc.; `.expected` + `check_both_full` | |
| P08.5.11 | `nounwind` e `nosync` em todo corpo MIR e todo declare de runtime | §5.11 | PARTIAL | `items.rs:28` (`nounwind nosync` em declares); corpos: `codegen.rs:llvm_function_attributes_proven_and_conservative` (l.8482) | cobertura de **todos** os declares não afirmada |
| P08.5.11b | `willreturn`/`norecurse`/`memory(none|read)` só quando provado (ponto fixo) | §5.11 | OK | `codegen.rs:8482`, `:8582` (recursão nega) | falta caso de laço infinito e chamada indireta explícitos (inspeção não feita) |
| P08.5.11c | `tn_bounds_check*` fora da whitelist `willreturn` | §5.11 | UNTESTED | busca da whitelist não localizada em teste | |
| P08.5.12 | `print` por tipo/largura §5.12 | §5.12 | OK | `body.rs:4615-4676`; `tests/codegen/wide_integer_print.tn` + testes G18 | tipo fora da tabela → E0801 (loud) |
| P08.6.2 | Sem semântica de Alloc/Drop inventada | §6.2 | UNVERIFIED | | |
| P08.6.5 | Emissao deterministica | §6.5 | OK | `llvm_emission_is_deterministic`: duas invocacoes `check --emit-llvm` do mesmo caminho produzem IR byte-identico (classe + interface + genericos + laco) | `llvm_emission_is_deterministic` |
| P08.7.1 | E9003: construto MIR nao mapeado / falha interna | §7 | OK | falhas internas do backend vao para **E9003** (`body.rs` 9 sitios, `runtime.rs`, `globals.rs`); **E0801** fica so com ownership (Fase 09) - A08-04, rev 9 | — |
| P08.7.2 | E0802 mismatch ABI vs C | §7 | OK (rev 8) | E0802 removido da tabela: nao havia emissor e a paridade ABI/layout e uma propriedade diferencial, coberta por `llvm_aggregate_abi_matches_c` (struct grande por valor/sret, `read`/`write`, aninhado) | `llvm_aggregate_abi_matches_c` |
| P08.7.3 | E9003 ICE LLVM | §7 | PARTIAL | `codegen-llvm/globals.rs::unsupported_initializer` emite E9003 para um initializer de modulo que o backend nao materializa (Array, tipo sem forma de initializer, `distinct` sem base, contagem divergente) - A08-08, 2026-10-29 | caminho latente; sem forma-fonte |
| P08.8.1 | Plano: run-pass, codegen-check, diferencial, debug, abi | §8 | PARTIAL | todos exceto abi sret e codegen-check em corpus | |
| P08.9.1 | DoD 1 — executável nativo roda | §9 | OK | `codegen.rs` (`check_both`) | pula se `clang` ausente |
| P08.9.2 | DoD 2 — todo run-pass passa em LLVM | §9 | PARTIAL | 372 com oráculo executado; 77 sem oráculo/justificativa; 42 check-only (2 com "build fails on both backends": `tests/methods/generic_extension_class.tn`, `tests/typepack/pack.tn`) | `tn test` check-only (`test_runner.rs:8`) |
| P08.9.3 | DoD 3 — diferencial exato | §9 | PARTIAL | `check_both*` + `run_pass_expected_sidecars` | |
| P08.9.4 | DoD 4 - verificacao passa para todo teste | §9 | OK | `opt -passes=verify` no corpus inteiro (`corpus_ir_passes_opt_verify`); `opt` agora e obrigatorio, nao opcional - A08-05 | `corpus_ir_passes_opt_verify` |
| P08.9.5 | DoD 5 — debug metadata em `--emit-llvm` | §9 | OK | teste l.8689 | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E0801 | — | ownership (Fase 09); nao e um codigo da Fase 08 desde a rev 9 (A08-04) | — | N/A |
| E9003 | §7 ICE do backend LLVM | `codegen-llvm/body.rs` (construto nao mapeado/fallback `i32`), `globals.rs` (initializer nao materializavel), `runtime.rs` (retorno) | nenhum que afirme um codigo antigo; coberto por `opt -passes=verify` e pelos testes de IR | OK (rev 9: absorve o antigo E0801 do backend) |
| E0803 | não na spec | `driver/src/pipeline.rs:1370` (falha de link LLVM) | `codegen.rs:1461` (comentário) | órfão |
| E0313 | §5.10 | Fase 3 | `tests/typecheck/*` | fora do escopo |

## 3. Verificação do banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| "textual LLVM IR compiled by clang 22" | verdadeira | `link:build_llvm`, `runtime.rs:166` |
| rev 6 `@tn_print_u64` `nounwind nosync` | verdadeira | `items.rs:28` região; `body.rs:4630` |
| rev 5 DWARF always-on | verdadeira | `debug.rs`, teste l.8689 |
| rev 5 `nounwind/nosync/willreturn/norecurse/memory` | verdadeira p/ casos testados | `codegen.rs:8482,8582` |
| rev 5 packed `align 1`, globais `align A` | verdadeira | `codegen.rs:8612,8645` |
| "§9.1: 369 passed / 189-test suite / 180 run-pass fixtures" | **desatualizada**: baseline atual 966/0 (`docs/audit/_baseline_tn_test.txt`), 458 `#[test]` em `codegen.rs`, 491 run-pass | |
| "§9.2: harnesses are check-only by design" | parcialmente falsa: `run_pass_expected_sidecars` executa 372 fixtures em ambos os backends | `codegen.rs:11205`, `test_runner.rs:7-13` |
| "3 type-invalid + 8 non-emittable fixtures" | não reproduzível sem rodar; 2 dos 3 reclassificados | ver P08.9.4 |
| "`@align(N)` on globals ignored by ty" | não verificado | |
| "masked gather/scatter, `--target-cpu=native` deferred" | DEFERRED: `rg Gather` mostra `Rvalue::Gather/Scatter` existem; mascarado: UNVERIFIED | `data.rs:356-362` |

## 4. Design ↔ spec
- `docs/plans` mantém Fase 8 como "principal backend", mas todo o conteúdo estrutural (places, Switch, Call terminador) é herança da Fase 6 que o MIR real não tem.
- Spec §5.2 "blocks in RPO" e §6.5 determinismo: não implementados/não testados.
- Spec §9.1 contém números de suíte e datas (2026-09-24) — estado, não regra; deve migrar para `docs/status/phase-08.md`.
- Aberto na spec §12 (flags de otimização): decidido de fato — `-O{n}` do CLI, default 0 (`cli.rs:123`).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | layout §4 diverge do real (Result) |
| algoritmo por pass | 2 | §5.8, §5.11 muito concretos (ponto fixo de atributos) |
| exemplo trabalhado | 0 | nenhum IR esperado |
| tabela de erros | 1 | E0802 removido na rev 8 (A08-09); E9003 e o ICE do backend; E0801 devolvido ao ownership na rev 9 (A08-04) |
| interfaces | 1 | `emit_llvm(mir_bodies, layout, ...)` ≠ `emit(&Mir,&BackendInputs)` |
| critérios de aceite | 1 | DoD 4 sem script de varredura |

## 6. Gaps candidatos
| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| Overflow/÷0/shift sem política; `add`/`sdiv`/`shl` crus (LLVM) vs `+`/`/`/`<<` crus (C) ⇒ UB/poison divergente | design-open | P08.5.4b | **alta** | DESIGN + codegen-* |
| Função com valor sem return ⇒ `unreachable` no LLVM (E0502 ausente) | impl-defect | P08.5.6b | **alta** | analyses |
| `print` de tipo não suportado: LLVM E0801 vs C silencioso (paridade quebrada) | impl-defect | P08.5.12 | **alta** | codegen-c/body.rs:2607 |
| (**fechado**, A08-04) E0801 tinha dois sentidos (ownership e backend); a rev 9 da E0801 ao ownership e as falhas internas do backend viram **E9003** (LLVM) / **E9002** (C) | spec-defect | P08.7.1 | media | diag/analyses |
| (**fechado**, A08-05) Nao havia varredura `opt -verify` do corpus e `opt` era opcional; `crates/driver/tests/llvm_verify.rs` verifica todo fixture que type-checka (782) e falha se `opt` faltar | test-missing | P08.3.2, 9.4 | media | driver/tests |
| (**fechado**, A08-06) Os 77 run-pass sem oraculo e o pulo silencioso sem `clang` foram fechados: 724 com `.expected`, 53 check-only documentados, 0 pendentes, e `clang_is_required_for_the_llvm_gate` (A07-06); o sidecar roda LLVM por padrao e C so com `TN_C_DIFFERENTIAL=1` | test-missing | P08.9.2 | media | tests |
| generic classes are rejected early with E2205; instantiation (class monomorphization) not implemented (`generic_extension_class.tn`) | impl-defect | P08.9.2 | média | codegen-*/ty |
| (**fechado**, A08-08) Globais de array fixo caiam em `zeroinitializer`; o caminho e latente (o front end rejeita o initializer com E4502) e o backend agora emite **E9003** em vez de zerar em silencio, para Array e para qualquer tipo/aridade sem forma de initializer | impl-defect | P08.7.3 | media | codegen-llvm/globals.rs |
| (**fechado**, A08-09) E0802 nunca emitido e sem teste sret/ABI: a rev 8 remove o E0802 do §7 (paridade ABI e diferencial) e `llvm_aggregate_abi_matches_c` cobre retorno grande/sret, `read`/`write` e aggregate aninhado | test-missing/spec-defect | P08.7.2-3, 8.1 | baixa | codegen-llvm |
| (**fechado**, A08-10) Blocos saiam na ordem de criacao do MIR e nao havia teste de determinismo; agora a emissao segue RPO (`block_rpo`) e duas emissoes do mesmo programa sao byte-identicas | impl-defect/test-missing | P08.5.2b, 6.5 | baixa | codegen-llvm/body.rs |
| Uma linha de fonte com coluna > 65535 emite `!DILocation(…, column: N)` sem clamp e o clang rejeita o IR (`E0803`: "value for 'column' too large, limit is 65535"); reproduzido com `print(x)` após 65540 espaços — **corrigido 2026-10-27 (A08-11)**: `dbg_loc` clampa a coluna em 65_535 (chave de dedupe incluída); a linha continua a identificar a instrução | impl-defect | P08.5.8 | média | codegen-llvm/debug.rs:98 |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-08.md`: banner l.3-52 inteiro (histórico de revisões + "Implementation status"), §9.1 completo (tabela de auditoria com números), nomes de gaps G02/G04/G09.
- Mapa de código: tipos `types.rs:llvm_type`; corpo `body.rs:emit_body/emit_stmt/rvalue`; print `body.rs:emit_print`; debug `debug.rs`; atributos (`items.rs`/`lib.rs` ponto fixo); runtime `runtime.rs`; link `link/src/lib.rs:build_llvm`.
- Falta criar: script/teste de varredura `opt -passes=verify` sobre o corpus; teste de determinismo; decisão e implementação da política de overflow; E0802 removido na rev 8 (A08-09; E9003 landou em A08-08); E0801 renumerado no backend para E9003/E9002 (rev 9, A08-04).
- Exemplo sugerido (verificável): `tests/codegen/emit_llvm.tn` com `--emit-llvm`, esperado `define dso_local i32 @tn_f..` + `!DISubprogram`.
- Incógnitas: paridade C/LLVM com `-O2` para UB aritmético (precisa spike com `check_both` em `-O2`); alcance real de `zeroinitializer` em globais de array.
