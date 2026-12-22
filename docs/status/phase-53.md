# Phase 53 — Public ABI and Dynamic Libraries — estado de implementação
> Spec: [`phase-53-public-abi-dynamic-libraries.md`](../plans/phase-53-public-abi-dynamic-libraries.md) · Revision 37 · Auditoria: [`docs/audit/phase-53.md`](../audit/phase-53.md) (2026-10-11)

## 1. Estado

Classe (do banner): **Partial**.

- Implementado (rev 8, I2 primeira fatia, 2026-11-08): `extern(public) function` com `@abi("familia", major = N)`, assinatura só com escalares inteiros/float e resultado `unit`, símbolo derivado `tn_public.<familia>.<major>.<nome>`, `extern(public) let` = E5301, E5302-E5308 (spec §2.20). Código: `ty::public_abi`, `ast::ExternAbi::Public`, `Resolution::def_package`. Testes: `tests/public_abi/*`, `tests/ffi/extern_public_let_e5301.tn`, `crates/driver/tests/packages.rs::a_public_family_must_start_with_the_declaring_package_name`.
- Rev 9 (I2 segunda fatia): o símbolo exportado é um thunk LLVM em volta do corpo interno; `bool` implementado (byte na fronteira, valor fora de 0/1 termina o processo). Teste com chamador C: `crates/driver/tests/public_abi.rs`.
- Rev 10 (I2 terceira fatia): parâmetro `read Slice<escalar>` como `(ptr, len)` com validação de nulo; `write` slice = E5308; retorno de slice, `Slice<bool>` = E5307.
- Rev 11 (I2 quarta fatia): `T?` de escalar/`bool` como parâmetro (tag, valor) e como resultado (ponteiro de saída inicial); tag fora de 0/1 termina o processo.
- Rev 37 (§2.13): o build exige o major bump contra um baseline: `--abi-baseline PATH` ou `target.abi_baseline("path")` em `build.tn` (a flag vence e avisa W5314); `breaking` (mesma família e major, qualquer diferença) é E5314, baseline inutilizável é E5315; `tn check` nunca compara. Testes `crates/driver/tests/abi_baseline.rs`.
- Rev 36 (P53-14): política de panic por alvo documentada em §2.9 (terminar o processo em todo alvo; mensagem `typednative: ...` e `abort()`; nada roda na saída; status implementation-defined). Medido no Windows: `0xC0000409`; a linha Linux é `SIGABRT` por definição e não foi executada aqui. Testes em `public_abi.rs` (14 modos + controle do destrutor).
- 2026-11-19 (A53-08): **E5310** passa a ser emitido (`-> read/write Iface` numa função pública); testes novos: `interface_borrowed_result_e5310.tn`, `tests/typecheck/dynlib_no_unload_e2801.tn` e o modo `i` do host C (um panic interno termina o processo, não desenrola).
- Rev 35 (A7): `@abi("família", major = N);` em nível de arquivo dá a identidade a toda função `extern(public)` do arquivo que não tem `@abi` próprio (segundo é E5311). Estado verificado em 2026-11-19: 17 testes Rust e 70 fixtures passam; auditoria reescrita sobre a rev 35.
- Rev 34 (I4b-2d): import sem corpo — `extern(public) function f(...): R;` é uma chamada pelo endereço do símbolo `tn_public.<família>.<major>.<nome>` com a projeção de fio de um ponteiro público; o linker resolve (`--link <PATH>`, e `tn build --shared` publica `<nome>.lib` no Windows); E5304 não se aplica a import; a assinatura não é verificada no link. Teste: `a_bodyless_public_import_is_linked_and_called`.
- Rev 33 (I4b-2c): `std.dynlib.load<Api>(path, family, major)` liga todos os campos de um struct de ponteiros públicos de uma vez (`public_required<Api>()` gera a tabela de membros, `tn_dl_load_api` no runtime); falha em um campo falha tudo; E5313 para struct vazio ou campo que não é função pública. Teste: host TypedNative em `public_abi_loader.rs`.
- Rev 32 (I2): parâmetro `read`/`write` de interface em ponteiro de função público (par `{context, vtable}` em slot da pilha do chamador, fixado durante a chamada e solto depois); interface retornada, em célula ou `Slice` de interface seguem E5307. Teste: host TypedNative em `public_abi_loader.rs`.
- Rev 31 (I2): a assinatura de um ponteiro de função público aceita célula (`T?`, `Result`, registro `@repr(public)`) e `Slice<escalar>`; a chamada projeta como uma função pública (célula `read` por ponteiro, resultado por ponteiro de saída validado, fatia como ponteiro e comprimento). Interface, ponteiro de função, célula `write`, `Slice` devolvido e opcional aninhado seguem E5307/E5308. `bind<F>` alcança todos esses membros.
- Rev 30 (I4b-2b): `function_at<F>(addr)` (valor de função pública a partir de um endereço), `public_required<F>()` (texto canônico exigido de um membro), `tn_dl_member` (comparação por linhas inteiras), `std.dynlib.Library.open` e `bind<F>`; tipo de ponteiro público dentro de corpo validado depois dos registros `@repr(public)`. Falta o `load<Api>` automático e a importação sem corpo.
- Rev 29 (I3f): política de liberação por objeto (diferida, padrão; ou dona: proxy fixado num registro, o `release` do host só roda pela biblioteca ou pelo `shutdown`), `tn_public_shutdown_v1` (registro do mais novo ao mais antigo, depois a fila de vazamentos; reentrante), `tn_public_pending_v1`. Sem gancho de `DllMain`: descarregar sem `shutdown` ou terminar o processo não libera nada e não falha. Testes com host C e a DLL no Windows (`detach.c`, 7 cenários).
- Rev 28 (I3e): interface por `move` com `release` explícito (E5312 sem ele) e fila de vazamentos — proxy gerenciado `{context, vtable, flags, release}`, flag atômico compartilhado, varredura enfileira sem rodar código do host, descarga na próxima entrada ou em `tn_public_drain_leaks_v1`; par devolvido pela própria biblioteca devolve o pin. `move` dentro de `T?`/`Result`/registro/método segue E5307/E5309.
- Rev 27 (I4b-2a): inicialização do runtime da biblioteca — cada thunk de fronteira chama `tn_public_enter`/`tn_public_leave`; a primeira entrada faz `tn_gc_init` e registra as raízes globais (`tn_public_roots`); thread desconhecida é registrada durante a chamada. Falta o `DynamicLibrary.load<Api>` tipado, função a partir de endereço e importação de função pública sem corpo (I4b-2b).
- Rev 26 (I4b-1): `tn build --shared`, provedor `tn_dl_open/symbol/check` no runtime, módulo `std.dynlib` (`LoadError`, `Library.load/symbol`), validação do descritor em tempo de execução. Falta o `DynamicLibrary.load<Api>` tipado, função a partir de endereço, importação de função pública sem corpo e inicialização do runtime da biblioteca (I4b-2).
- Rev 25 (I4a): descritor `tn_public_descriptor_v1` (imagem binária + texto canônico), fingerprint FNV-1a 64, manifesto `.tnabi`, `--emit-abi`, `tn abi dump|diff`, E5311 (uma família/major por biblioteca). O lado consumidor (`load`, validação em tempo de execução, `LoadError`, importação de função pública sem corpo) é o I4b e espera o provedor de biblioteca dinâmica da Phase 51.
- Rev 24 (I2): ponteiro de função público (`FunctionAbi::Public`): escalares/`bool`/enum público, endereço do thunk de fronteira, chamada valida o resultado; célula na assinatura E5307; campo de registro e função comum seguem não implementados.
- Rev 23 (I3d): interface implementada pelo host como parâmetro emprestado (vtable estrangeira via proxy + itable estrangeira, resultado validado); `move` de interface segue E5307 (sem drop determinístico de interface na linguagem).
- Rev 22 (I3c): métodos de interface com `T?`/`Result`/registro (ponteiro de saída antes do receptor) e interface como payload de `T?`/`Result`.
- Rev 21 (I3b): interface como parâmetro `read`/`write` (ponteiro para o par); mapeia a vtable pública de volta para a itable interna; ponteiro/contexto nulo ou vtable desconhecida termina; sem pin/unpin.
- Rev 20 (I3a): interface devolvida (classe) implementada — tabela de pins (`tn_gc_pin`/`tn_gc_unpin`), vtable pública `[drop, thunks]`, par `{context, vtable}` pelo ponteiro de saída; E5309; parâmetro/dentro de célula segue E5307 (I3b/I3c).
- Rev 19 (I3 aberto, só spec): interface com posse por *pinning* — o objeto é classe (já devolvível; struct é E2511), `context` fixado numa tabela de pins contada (`tn_gc_pin`/`tn_gc_unpin`), slot 0 da vtable = drop (unpin), demais slots = thunks de fronteira; E5309/E5310. Fatias I3a-I3d.
- Rev 18 (I2 décima primeira fatia, decisão B1): `write Slice<scalar>` é o buffer de saída do chamador, `(ptr, len)` como o `read`, sem posse atravessando a fronteira; `Slice` retornado segue E5307 até o I3.
- Rev 17 (I2 décima fatia, decisão A1): `T?`, `Result` e registros são uma célula única por ponteiro (parâmetro `read` = um `ptr`, resultado pelo ponteiro de saída); substitui o parâmetro `T?` de duas palavras da rev 11. Registro em `T?`/`Result` e `Result` como parâmetro implementados; payload presente e braço ativo são validados.
- Rev 16 (I2 nona fatia): enum público como payload de `T?` (parâmetro e resultado) e de `Result` (resultado); payload opcional presente inválido termina. Registro em `T?`/`Result` e enum em `Slice` seguem E5307.
- Rev 15 (I2 oitava fatia): enum `@repr(public, iN)` sem payload e não genérico; valor no fio é o inteiro, só discriminantes declarados são válidos (também como campo de registro). Sem repr inteiro/payload/genérico E5308; dentro de `T?`/`Slice`/`Result` E5307.
- Rev 14 (I2 sétima fatia): campos `bool` (um byte, ≠0/1 em qualquer profundidade termina) e registros `@repr(public)` aninhados em um registro público; aninhado sem `@repr(public)` E5308, opcional/slice E5307.
- Rev 13 (I2 sexta fatia): `@repr(public) struct` de campos inteiros/float (ordem de declaração, alinhamento natural = layout C); `read` por ponteiro (nulo termina), resultado pelo ponteiro de saída. Campo `bool`/registro/opcional/slice E5307; genérico, `@align`/`packed`, struct sem `@repr(public)` e `write` E5308; enum E5307; classe E3202.
- Rev 12 (I2 quinta fatia): `Result<T, E>` plano (escalar/`bool`/`unit`) só como resultado, célula `{ tag, union }` com tag 0 = ok, via ponteiro de saída.
- Não implementado (2026-11-19): constantes públicas (§2.12), catch-and-convert e handler configurável de panic (§2.9, L2; a política de terminar o processo está documentada na rev 36), `String`/`usize`/`isize`/`Slice` mutável não escalar (excluídos por decisão, §2.15 item 4), Hot reload e `unload` ficam fora do MVP.
- Superfície atual: ver a auditoria (`docs/audit/phase-53.md`, rev 35), com o veredicto de cada regra e dos diagnósticos E5301-E5313.
- `@repr(public)` cai em E3202 (diagnóstico genérico, com teste `repr_public_rejected_e3202.tn`).
- Fatias 53-R1 e 53-R2 especificadas na rev 3 (P53-07, P53-08 decididas, sem implementação); 53-R4 especificada na rev 4 (P53-09 decidida; P53-10 aberta); 53-R3 BLOCKED (P53-08 parcial); spec é essencialmente um Plan (PARTIALLY READY).
- Decisão do usuário: SPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| — | sem causa-raiz atribuida | A53-01, A53-02, A53-03, A53-06, A53-08, A53-04, A53-07, A53-05 |

<!-- rc:end -->

- Veredictos (reescritos em 2026-11-19 sobre a rev 35, atualizados até a rev 37): OK 26, PARTIAL 2, DEFERRED 2, UNVERIFIED 1, MISSING 1 (total 32 regras).
- Banner (verificação, §3 da auditoria):

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Partial" | verdadeira | as constantes públicas (§2.12) seguem fora |
| "§2 é normativa e vincula os incrementos de §6" | verdadeira (declarativa) |  |
| §7 "E2405 allocated by Phase 24 rev 12" | UNVERIFIED | não conferi o CHANGELOG da Fase 24 |

- Banner (auditoria, rev 35): nenhuma afirmação falsa; "E2405 allocated by Phase 24 rev 12" (§7 da spec) não verificada (UNVERIFIED).
- O banner original (Revision) não tinha histórico de revisões além da descrição da fatia 53-R5; preservado em §8.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A53-01** (média, design-open) — G1 P53-07 (`@abi`/família) em aberto — regras: R1; dono: Phase 53 Design + 44
  - **A53-02** (média, design-open) — G2 P53-08 (projeções Slice/Result/String/owned interface) em aberto — regras: R2/R3; dono: 46/50/52/53
  - **A53-03** (média, design-open) — G3 P53-09 descriptor/epoch/fingerprint/erros em aberto — regras: R4, §2.10; dono: 49/53
  - **A53-04** (baixa, spec-defect) — G4 Política de panic por alvo não documentada — regras: §2.9; dono: runtime-c / 53
  - **A53-05** (baixa, test-missing) — G5 Nenhum teste afirma que `extern(public)` / `@repr(public)` são rejeitados — regras: §2.11, §3; dono: tests/ffi
  - **A53-06** (baixa, impl-defect) — G6 Mensagem de E4901 não distingue `public` reservado — regras: §2.11; dono: parser/item.rs
  - **A53-07** (baixa, spec-defect) — G7 Spec diz que linhas 2–4 de §4 têm "resultado requerido" sem código/estágio — regras: §4; dono: spec

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P53.2.1 | MISSING | nenhum loader (`rg DynamicLibrary` vazio) — sem superfície; vacuamente verdadeira | — |
| P53.2.2 | UNTESTED | ausência de `unload` em `crates/`/stdlib por `rg` — satisfeita por ausência; sem teste negativo (`library.unload()` não resolve, mas sem biblioteca `DynamicLibrary` nem o tipo existe) | — |
| P53.2.3 | DEFERRED | — — sem superfície que o aceite | — |
| P53.2.4 | MISSING | sem loader — depende de Phase 51 (loader hospedado) + 53-R4 | — |
| P53.2.5 | UNVERIFIED | Phase 45 regra existente, não auditada aqui — sem `load` | — |
| P53.2.6 | UNVERIFIED | convenção de uso, não regra verificável por compilador | — |
| P53.2.7 | OK | check.rs:reject_empty_interfaces — única regra com superfície; regra é da Phase 52 | tests/interfaces/interface_empty_unsupported.tn (+ positivo transitivo interface_inherits_requirement.tn) |
| P53.2.8 | UNVERIFIED | linguagem não tem unwind (Phase 49 §4.6); panic aborta (runtime-c/lib.rs:776, Phase 50 §6.1) — não existe fronteira pública, então nada a testar | — |
| P53.2.9 | MISSING | sem documento por alvo; L2 da spec admite | — |
| P53.2.10 | MISSING | sem `load` — enum de erros bloqueada (L1) | — |
| P53.2.11 | MISSING | `extern(public)` é rejeitado como ABI desconhecida (E4901, parser/item.rs:252), logo a forma-fonte **é** diagnosticada, mas pelo motivo errado/genérico — comportamento aceitável; mensagem diz "expected C or native" | tests/ffi/unknown_abi.tn usa `Foo`, não `public` |
| P53.2.12 | MISSING | sem superfície — "exact model lands with 53-R2" | — |
| P53.2.13 | MISSING | sem tooling (`abi diff` inexistente) — P53-10 aberto | — |
| P53.1.1 | DEFERRED | — — nenhum diagnóstico dedicado; exclusão por inexistência do domínio | — |
| P53.3.1 | DEFERRED | `@repr(public)` → E3202 (check.rs:validate_repr), `extern(public)` → E4901 — formas-fonte não aceitas silenciosamente | — |
| P53.4.1 | PARTIAL | só linha 1 tem código/teste (E2405) — linhas 2–4 sem código | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2405 | §2.7, §4 | ty/check.rs:2914 | tests/interfaces/interface_empty_unsupported.tn | OK |
| E4901 (reuso implícito para `extern(public)`) | não citado | parser/item.rs:252 | unknown_abi.tn (nome `Foo`) | UNTESTED p/ `public` |
| E3202 (reuso implícito para `@repr(public)`) | não citado | ty/check.rs validate_repr | tests/enums/repr_unknown_arg.tn (outro arg) | UNTESTED p/ `public` |
| faixa E53xx | "(unallocated)" `IMPLEMENTATION_PLAN.md:156` | — | — | n/a |

## 5. Mapa de implementação (informativo)

- Mover para `docs/status/phase-53.md`: banner linhas 3–4 inteiras; §6 coluna "Entry condition" parcialmente; §7 Evidence; §5 L1–L3 como "limitations" de estado.
- Para o formato v2 manter em §2 só R5 (R1–R4 viram "Escopo e não-objetivos" + Decision Matrix §10 com P53-07..14).
- Mapa de código para regras não-OK: não existe; única âncora é `ty/check.rs:reject_empty_interfaces`. Faltam: novo `ExternAbi::Public` em `ast`/`parser`, atributo `@repr(public)`, tabelas `ty::TypeTables.public_*`, descriptor emitido por `codegen-*`, loader em stdlib/runtime (Phase 51).
- Exemplo trabalhado sugerido: nenhum verificável; propor após P53-07/08.
- Incógnitas (spike): formato de descriptor/fingerprint; mecanismo de contenção de panic por alvo; projeção de interface owned entre bibliotecas.

## 6. Incrementos

| Inc | Conteúdo | Estado |
|---|---|---|
| I1 — regras de lifecycle/evolução | §2 | sem código próprio; apenas §2.7 tem superfície (Phase 52) |
| I2 — superfície de declaração Public ABI | `extern(public)`, `@repr(public)`, família/major | bloqueada (P53-07/P53-08) |
| I3 — interfaces públicas e ownership | criação, dispatch, drop | bloqueada (P53-08) |
| I4 — loader e validação | load tipado, descriptor/epoch/fingerprint, enum de erros | bloqueada (P53-09/P53-10, Phase 51) |

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Not started — the ready set of §2 is normative and binds the increments of §6. Nothing specified here has an implementation yet, except the interface-validation rule §2.7 inherits from Phase 52, which is landed and traced in §7.
~~~~

### §7 — Evidence

~~~~text
One rule in §2 has a surface today. **§2.7** is Phase 52 52C's landed interface validation — **E2405**, allocated by Phase 24 rev 12 — locked by `tests/interfaces/interface_empty_unsupported.tn` and the derived-interface positive case `tests/interfaces/interface_inherits_requirement.tn`.

Every other rule binds an increment with no code yet: there is no public-ABI declaration surface to reject a mutable global, no loader to return a typed view, and no boundary thunk that could let an unwind escape. They are recorded rather than claimed as tested, and each increment that lands one must bring its own evidence (the Plan's §4 requires exactly that).
~~~~

## 8. Histórico de revisões

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 1 (the lifecycle/evolution slice — 53-R5 — is specified from the Design draft `typednative_phase_53_public_abi_dynamic_libraries_rev1.md` (Draft Design Revision 1, §§44–55) and the Feature Plan `phase-53-public-abi-dynamic-libraries-plan.md`; the declaration, projection, interface and loader slices stay blocked and carry no normative rule)
~~~~
