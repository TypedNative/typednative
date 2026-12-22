# Auditoria — Phase 53 Public ABI and Dynamic Libraries

## 0. Cabeçalho

- spec: `docs/plans/phase-53-public-abi-dynamic-libraries.md`, **Revision 35** (frozen). Esta auditoria foi **reescrita em 2026-11-19** sobre a rev 35: a versão original (2026-10-11) auditava a rev 1, quando a fase era só um Plan e nada tinha superfície.
- banner: **Partial**. A fase implementa a declaração pública (`extern(public)`, `@abi`, `@repr(public)`), o thunk de fronteira, interfaces públicas (I3a-I3f), ponteiros de função públicos, o descritor, o manifesto e `tn abi dump|diff`, o provedor de biblioteca dinâmica (`std.dynlib`, `load<Api>`) e a importação sem corpo. O que segue fora: `String`, `usize`/`isize` e `Slice` mutável não escalar (excluídos por decisão, §2.15 item 4), constantes públicas (§2.12) e a captura/conversão de panic (só a terminação do processo existe, §2.9).
- design: `docs/design/typednative_phase_53_public_abi_dynamic_libraries_rev1.md`.
- código: `crates/ty/src/public_abi.rs` (E5302-E5310, E5312), `crates/ty/src/abi.rs` (E5306), `crates/parser/src/item.rs` (E5301, E5311 e o `@abi` de arquivo), `crates/driver/src/pipeline.rs` (E5311, `--emit-abi`), `crates/driver/src/abi_tool.rs` (`tn abi`), `crates/ty/src/public_manifest.rs` (texto canônico, fingerprint, descritor), `crates/mir/src/lower.rs` (E5313, `public_required`/`function_at`), `crates/codegen-llvm` (thunks de fronteira), `crates/runtime-c` (`tn_dl_*`, `tn_public_*`, tabela de pins), `std.dynlib`.
- testes: `tests/public_abi/*` (85 arquivos, 70 programas), `tests/ffi/extern_public_let_e5301.tn`, `tests/ffi/repr_public_rejected_e3202.tn`, e três binários Rust em `crates/driver/tests/`: `public_abi.rs`, `public_abi_loader.rs` (C host e TypedNative host contra uma DLL real), `public_abi_manifest.rs`. Reexecutado em 2026-11-19: 17 testes Rust e 70 fixtures passam; `reverify_gaps.py` OPEN=0 DRIFT=0 REGRESSION=0 ok=192.

**Natureza do documento.** Até a rev 2 a fase era essencialmente um Plan (só 53-R5 normativo). Desde a rev 3 as fatias R1-R4 foram especificadas e implementadas por incrementos (I2, I3a-I3f, I4a, I4b-1, I4b-2a-2d), cada um com revisão própria. Relato abaixo separa "regra implementável" (R) de "inventário/política" (I).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P53.2.1 | Biblioteca pública carregada fica residente até o fim do processo (R) | §2.1 | OK | `std.dynlib` não tem descarregamento; `a_typednative_host_loads_through_std_dynlib` | satisfeita por construção |
| P53.2.2 | Sem API `unload()` (R) | §2.2 | OK | `tests/typecheck/dynlib_no_unload_e2801.tn` (`lib.unload()` é E2801) | |
| P53.2.3 | Hot reload fora do MVP (I) | §2.3 | DEFERRED | — | sem superfície que o aceite |
| P53.2.4 | Ciclo load → validate → typed root → use (R) | §2.4 | OK | `tn_dl_open/check/member`, `std.dynlib.Library.open`/`bind`/`load<Api>`; `a_typednative_host_binds_members_by_type_and_calls_them` | ordem de validação de §2.16 |
| P53.2.5 | `import`/`load` não executam inicialização de módulo | §2.5 | OK | a linguagem não tem inicializador de módulo que rode código: um global ou `const` que precisa de execução é E4502 (`tests/phase45/global_runtime_init.tn`, `const_runtime_init.tn`); o runtime da biblioteca só inicia na primeira entrada (§2.23) | satisfeita pela regra da Fase 45 |
| P53.2.6 | Inicialização do plugin é API explícita (I) | §2.6 | UNVERIFIED | convenção de uso, não regra verificável pelo compilador | |
| P53.2.7 | Interface vazia inválida (E2405) | §2.7 | OK | `tests/interfaces/interface_empty_unsupported.tn`, `interface_inherits_requirement.tn` | regra da Fase 52 |
| P53.2.8 | Falha é dado; unwind nunca cruza a fronteira | §2.8 | OK | a linguagem não tem unwind; valor inválido na fronteira e um panic interno (índice fora do limite em `index_of`) terminam o processo (`a_c_caller_sees_the_wire_form_and_a_bad_bool_byte_terminates`, modos `bad` e `i`) | |
| P53.2.9 | Política de panic documentada por alvo e testada (P53-14) | §2.9 | OK | spec rev 36: tabela por alvo (mecanismo, sítios de terminação, nada roda na saída, status implementation-defined); `crates/driver/tests/public_abi.rs` (14 modos, `typednative: ` em stderr, SIGABRT sob `cfg(unix)`, controle do destrutor) | medido no Windows: `0xC0000409`; Linux verificado em 2026-11-29 (WSL2, 14 modos SIGABRT, `linux-probe.ps1 -Confinement -Zig`) |
| P53.2.10 | `load` retorna `Result<Api,E>` | §2.10 | OK | `std.dynlib.load<Api>` e `LoadError` (§2.16 item 5, §2.27) | `a_typednative_host_loads_through_std_dynlib` |
| P53.2.11 | Global público mutável rejeitado | §2.11 | OK | **E5301**; `tests/ffi/extern_public_let_e5301.tn` | |
| P53.2.12 | Constantes públicas compile-time | §2.12 | MISSING | sem superfície | "o modelo exato chega com 53-R2"; não especificado além disso |
| P53.2.13 | Quebra exige major bump; resiliência excluída | §2.13 | OK | `tn abi diff` classifica; o build obriga o bump contra um baseline (`--abi-baseline`, `abi_baseline`, E5314; `crates/driver/tests/abi_baseline.rs`) | rev 37 |
| P53.2.29 | O build exige o major bump contra um manifesto de baseline | §2.29 | OK | E5314/E5315/W5314; seis testes em `abi_baseline.rs` (identical, bump, added/removed/changed, baseline inutilizável, `tn check` ignora, declaração e flag com W5314) | controle negativo: sem a comparação, dois testes falham |
| P53.1.1 | MVP exclui unload, hot reload, globais mutáveis, genéricos diretos, unwind, resiliência | §1 | DEFERRED | genérico público é E5308; mutável é E5301 | |
| P53.2.14 | Identidade: família e major (`@abi`, símbolo `tn_public.<família>.<major>.<nome>`) | §2.14 | OK | E5302-E5306, E5311; `abi_*_e5303`, `missing_abi_e5302`, `modules_coexist`, `modules_duplicate_e5305`, `symbol_collision_e5305`, `abi_on_*_e5306`; E5304 só em Rust (`packages.rs`) | `@abi` de arquivo (rev 35) |
| P53.2.15 | Valores de fronteira (conjunto fechado do MVP) | §2.15 | OK | escalares, `bool`, enum público, `Slice<escalar>`, `T?`, `Result`, registro `@repr(public)`; fixtures `scalar_run`, `bool_run`, `enum_run`, `slice_run`, `optional_run`, `result_run`, `record_run`, `cell_run` | `String`, `usize`/`isize` e `Slice` mutável não escalar ficam fora por decisão (E5307/E5308) |
| P53.2.16 | Descritor, descoberta, fingerprint e erros de carga | §2.16 | OK | `tn_public_descriptor_v1`, FNV-1a 64, `LoadError`; `a_c_host_loads_validates_and_calls_a_shared_library` | |
| P53.2.17 | Manifesto, `dump` e `diff` | §2.17 | OK | `.tnabi`, `--emit-abi`, `tn abi dump|diff`; `public_abi_manifest.rs` | |
| P53.2.18 | Interfaces públicas e posse | §2.18 | OK | `interface_run`, `interface_param_run`, `interface_cells_run`, `interface_move_run`, `host_interface_run`, E5309, E5310, E5312 | |
| P53.2.19 | Ponteiros de função públicos e callbacks | §2.19 | OK | `fnptr_run`, `fnptr_cells_run`, `fnptr_interface_param_ok`, `fnptr_*_e5307/e5308`, `fnptr_not_c_e0301` | |
| P53.2.20 | Diagnósticos da superfície de declaração | §2.20 | OK | E5301-E5313 emitidos e testados | |
| P53.2.21 | Texto canônico, fingerprint, imagem do descritor, manifesto | §2.21 | OK | `public_abi_manifest.rs` | |
| P53.2.22 | Provedor de biblioteca dinâmica | §2.22 | OK | `tn build --shared`, `tn_dl_*`, `std.dynlib`; `public_abi_loader.rs` | |
| P53.2.23 | Inicialização do runtime da biblioteca | §2.23 | OK | `a_library_that_allocates_runs_on_an_unregistered_host_thread` | |
| P53.2.24 | Interface por `move`: `release` explícito e fila de vazamentos | §2.24 | OK | `interface_move_run`, `interface_move_no_release_e5312`, host C | |
| P53.2.25 | Políticas de liberação e `shutdown` | §2.25 | OK | sete cenários de `detach.c` em `public_abi_loader.rs` | |
| P53.2.26 | Busca tipada de membro e valor de função pública | §2.26 | OK | `function_at_*`, `a_typednative_host_binds_members_by_type_and_calls_them` | |
| P53.2.27 | `load<Api>` automático | §2.27 | OK | E5313 (`load_api_empty_e5313`, `load_api_not_pointers_e5313`); `a_typednative_host_loads_through_std_dynlib` | |
| P53.2.28 | Importação sem corpo | §2.28 | OK | `a_bodyless_public_import_is_linked_and_called`, `bodyless_import_check`, `bodyless_import_bad_type_e5308` | a assinatura não é verificada no link (decisão da rev 34) |
| P53.3.1 | Fatias R1-R4 | §3 | PARTIAL | R1, R3 e R4 implementadas; R2 implementada para o conjunto fechado | o que sobra de R2 está excluído por decisão |
| P53.4.1 | Tabela §4: 4 falhas | §4 | PARTIAL | linhas 1 (E2405) e 3 (E5301) com código e teste; linha 2 vale por ausência de unwind; linha 4 por inexistência do domínio | |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2405 | §2.7, §4 | `ty/check/mod.rs` | `tests/interfaces/interface_empty_unsupported.tn` | OK |
| E5301 | §2.11, §2.20 | `parser/src/item.rs` | `tests/ffi/extern_public_let_e5301.tn` | OK |
| E5302 | §2.14, §2.20 | `ty/src/public_abi.rs` | `missing_abi_e5302` | OK |
| E5303 | §2.14, §2.20 | `ty/src/public_abi.rs` | quatro fixtures `abi_*_e5303` | OK |
| E5304 | §2.14, §2.20 | `ty/src/public_abi.rs` | só Rust (`packages.rs`) | OK (sem `.tn`: precisa de manifesto) |
| E5305 | §2.14, §2.20 | `ty/src/public_abi.rs` | `modules_duplicate_e5305`, `symbol_collision_e5305` | OK |
| E5306 | §2.20 | `ty/src/abi.rs` | `abi_on_extern_c_e5306`, `abi_on_plain_function_e5306` | OK |
| E5307 | §2.20 | `ty/src/public_abi.rs` | onze fixtures | OK |
| E5308 | §2.15, §2.20 | `ty/src/public_abi.rs` | quinze fixtures | OK |
| E5309 | §2.18 | `ty/src/public_abi.rs` | `interface_method_slice_e5309` | OK |
| E5310 | §2.18 item 5 | `ty/src/public_abi.rs` (`validate_public_fn`) | `tests/public_abi/interface_borrowed_result_e5310.tn` | OK (A53-08) |
| E5311 | §2.21 item 3 | `driver/src/pipeline.rs`, `parser/src/item.rs` | um teste | OK |
| E5312 | §2.24 | `ty/src/public_abi.rs` | `interface_move_no_release_e5312` | OK |
| E5314 | §2.29 | `driver/src/pipeline.rs` (`check_abi_baseline`) | `abi_baseline.rs` | OK |
| E5315 | §2.29 | `driver/src/pipeline.rs` | `abi_baseline.rs` | OK |
| W5314 | §2.29 | `driver/src/pipeline.rs` | `abi_baseline.rs` | OK |
| E5313 | §2.27 | `mir/src/lower.rs` | `load_api_empty_e5313`, `load_api_not_pointers_e5313` | OK |
| E3202 (`@repr(public)` em classe) | §2.15 | `ty/src/check` | `record_class_e3202`, `tests/ffi/repr_public_rejected_e3202.tn` | OK |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial" | verdadeira | itens de §0 que seguem fora (constantes, política por alvo, bump automático) |
| "§2 é normativa e vincula os incrementos de §6" | verdadeira | |
| §7 "E2405 allocated by Phase 24 rev 12" | UNVERIFIED | não conferi o CHANGELOG da Fase 24 |

## 4. Design ↔ spec

- Spec cobre Design §§44–55 (lifecycle) apenas; Design §§1–43, 56–80 (identidade, projeção, interfaces, loader, ferramentas) sem regra normativa (declarado bloqueado).
- Design §50 nomeia categorias de erro do loader; spec L1 as deixa sem nome — decisão aberta P53-09.
- Nenhum código assume resposta para P53-07..10.
- Conflito potencial: Plan §2 P53-05 "CONSTRAINED"; spec §2 promove regras a normativas e Plan §8 marca 53-R5 PARTIAL — consistentes.
- P53-12 (formato de fio/ descritor deve ser público) não coberto por spec.

## 5. Qualidade da spec (0/1/2)

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados concreto | 0 | descritor, family/major, fingerprint, vtable pública, projeções sem formato |
| algoritmo por pass | 0 | ordem de validação do loader (R4) bloqueada |
| exemplo trabalhado | 0 | nenhum código-fonte `extern(public)` de exemplo |
| tabela de erros | 1 | só shape; nomes de variantes e códigos E53xx não alocados |
| interfaces entre crates | 0 | `ty`/`driver`/`runtime-c`/loader sem contrato |
| critérios de aceite | 1 | §7 admite ausência de evidência; sem DoD por regra |

## 6. Gaps candidatos

| Gap | Classe | Regras | Sev. | Dono |
|---|---|---|---|---|
| G1 P53-07 (`@abi`/família) em aberto | design-open | R1 | média | Phase 53 Design + 44 |
| G2 P53-08 (projeções Slice/Result/String/owned interface) em aberto | design-open | R2/R3 | média | 46/50/52/53 |
| G3 P53-09 descriptor/epoch/fingerprint/erros em aberto | design-open | R4, §2.10 | média | 49/53 |
| G4 Política de panic por alvo não documentada | spec-defect (L2) | §2.9 | baixa | runtime-c / 53 |
| G5 Nenhum teste afirma que `extern(public)` / `@repr(public)` sao rejeitados | test-missing | §2.11, §3 | baixa (diagnosticados genericamente) | 2026-11-01 |
| G6 Mensagem de E4901 não distingue `public` reservado | impl-defect menor | §2.11 | baixa | parser/item.rs |
| G7 Spec diz que linhas 2–4 de §4 têm "resultado requerido" sem código/estágio | spec-defect | §4 | baixa | spec |
| G8 E5310 (interface emprestada em posição de resultado) estava declarado em §2.20 e nunca era emitido; a forma `-> read Iface` numa função pública só era recusada quando o corpo devolvia um parâmetro (E2511) — **corrigido 2026-11-19** (A53-08) | impl-defect | §2.18 item 5 | baixa | `ty/src/public_abi.rs` |

**Reavaliação 2026-11-19 (rev 35):** os gaps G1-G7 acima foram fechados (ledger A53-01 a A53-07). Nenhum achado de severidade alta: não há forma-fonte da fase aceita silenciosamente.

## 7. Dados de conversão v2

- Mover para `docs/status/phase-53.md`: banner linhas 3–4 inteiras; §6 coluna "Entry condition" parcialmente; §7 Evidence; §5 L1–L3 como "limitations" de estado.
- Para o formato v2 manter em §2 só R5 (R1–R4 viram "Escopo e não-objetivos" + Decision Matrix §10 com P53-07..14).
- Mapa de código para regras não-OK: não existe; única âncora é `ty/check.rs:reject_empty_interfaces`. Faltam: novo `ExternAbi::Public` em `ast`/`parser`, atributo `@repr(public)`, tabelas `ty::TypeTables.public_*`, descriptor emitido por `codegen-*`, loader em stdlib/runtime (Phase 51).
- Exemplo trabalhado sugerido: nenhum verificável; propor após P53-07/08.
- Incógnitas (spike): formato de descriptor/fingerprint; mecanismo de contenção de panic por alvo; projeção de interface owned entre bibliotecas.
