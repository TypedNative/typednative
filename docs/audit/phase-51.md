# Auditoria — Phase 51 OS, Filesystem, I/O & Process Library

## 0. Cabeçalho

- **spec:** `docs/plans/phase-51-os-filesystem-process-library.md`, Revision 14. Plan: `docs/plans/phase-51-os-filesystem-process-library-plan.md` (Feature Plan rev 5, "PARTIALLY READY ... Design proposal, not a frozen phase").
- **banner (1ª frase):** "**Partial** — rev 14 writes 51C-R6 (the P51-19 dispatch boundary) and records the neighboring §7.3 materialization gap; ..."
- **designs:** `docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md` §§3.1, 4.4, 6.1–6.3, 6.8, 8.2, 13, 14, 15 (relatório de design: `docs/audit/design-typednative_phase_51_os_filesystem_process_library_rev5.md`, ver fim).
- **código (verificado):**
  - biblioteca-fonte `.tn` embutida em `crates/resolve/src/stdlib.rs`: `STD_FS` (l.5059, `FsError`, `OpenOptions`, `OpenOptionsMethods`, `FileSystemAuthority`), `STD_ENV` (`EnvironmentView`), `STD_PROCESS` (`ProcessAuthority`), `STD_CONTEXT` (`ProcessContext`), `CORE_IO` (l.5246), `ALLOC_IO` (l.3042: `IoBuffer`, `IoWriteRegion`, `read_to_end`), `ALLOC_ENCODING` (l.3699: Base64/Hex/Utf16Le, `Codec`, `decode_all`, `encode_all`).
  - regra E5101: `crates/driver/src/pipeline.rs:~800-840` (usa `resolution.res.process_context`, definido em `crates/resolve/src/lower.rs:227`).
  - E2506: `crates/ty/src/check.rs:2171`. Entrada: `crates/codegen-c/src/runtime.rs:130`, `crates/codegen-llvm/src/runtime.rs:292`.
- **testes:** `tests/layers/` — `process_context.tn`, `fs_open_options.tn`, `io_dispatch_boundary.tn`, `io_dispatch_generic_refused.tn`, `codec_streaming_erased_refused.tn`, `core_io_{protocols,completion,copy_into,reader_writer}.tn`, `alloc_io_{buffer,read_buf,read_to_end,read_all_copy_to,buffered}.tn`, `alloc_encoding_{base64,hex,utf16_le,utf8,adapters,text,window,module}.tn`, `encoding_{codec_constructors,decode_all,encode_all,dynamic_codec,erased_adapter}.tn`; `tests/interfaces/interface_value_{write_local,read_projection,write_projection}.tn`; Rust: `crates/driver/tests/codegen.rs` (`process_context_differential`, `entry_signature_is_validated`, `fs_open_options_differential`, `alloc_encoding_*_differential`, `encoding_*_differential`).

## 1. Inventário de regras

A fase não numera regras por bullet; uso `P51.<§>.u<k>` (ordem de aparição) e o nome de regra da própria spec (51A-R*, 51B-R2, 51C-R*).

| ID | Regra (1 linha) | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P51.2.1.u1 | `main` de programa *construído* tem 0 params ou exatamente 1 `std.context.ProcessContext`; senão E5101 | §2.1 / Design §3.1 | OK | `driver/src/pipeline.rs` bloco `if building`; teste `codegen.rs:entry_signature_is_validated` | Teste cobre só `main(x: i32)`. Probe (tn build): 2 params e tipo de usuário homônimo `ProcessContext` também dão E5101 — sem teste |
| P51.2.1.u2 | check-only não aplica a regra | §2.1 | OK | `building` guard; `tests/layers/process_context.tn` (`//@ check-only`) | |
| P51.2.1.u3 | runtime entrega contexto zero-inicializado | §2.1 | OK | `codegen-c/src/runtime.rs:130`; `process_context_differential` ("7") | |
| P51.2.1.u4 | APIs reutilizáveis recebem a fatia, não o contexto (lint) | §2.1 | MISSING | nenhum lint em `rg` (crates) | Baixa; spec diz "lint, não proibição de tipo". Sem diagnóstico |
| P51.2.1.u5 | Sem provider ambiente (`IoProvider.current()`); import não concede autoridade | §2.1, §5 | UNTESTED | probe: `std.io.IoProvider.current()` → E0201 (símbolo não existe); sem teste | Verdade por ausência de superfície |
| P51.2.1.u6 | Operação usa o provider do receiver; filhos herdam | §2.1 | DEFERRED | sem provider (§8 I2) | Spec registra |
| P51.2.1.u7 | `scope_path` é valor-caminho; escopo não declarado é diagnóstico de build | §2.1/§5 | MISSING | `rg scope_path crates` = 0; nenhum teste | Spec/Plan (P51-09 do Plan) OPEN; superfície inexistente → nada aceito silenciosamente |
| P51.2.1.u8 | "Not yet enforced (L1)": só handle *concedido* confere autoridade | §2.1/§6 L1 | PARTIAL | `STD_FS`: `FileSystemAuthority {}` fabricável (probe p4 check OK: `ProcessContext(fa, ProcessAuthority(), EnvironmentView())`) | Documentado; inerte hoje |
| P51.2.2.u1 | Provider do recurso sobrevive aos recursos | §2.2 | DEFERRED | sem provider | |
| P51.2.2.u2 | Transferência entre tasks só se `ThreadTransferable/Shareable` | §2.2 | DEFERRED | sem recurso OS | |
| P51.2.3.u1 | Operação OS carrega `MaySuspend`+`OpaqueIO` estáticos | §2.3 | DEFERRED | nenhuma operação OS declarada | "no surface yet" (§8) |
| P51.2.4.u1 | read/write emprestado é curto, não faz loop | §2.4 | OK | `CORE_IO` `Reader.read_bytes`; `core_io_completion.tn`, `core_io_reader_writer.tn` | Fase 50 é a dona |
| P51.2.4.u2 | `read` → `0` em request não vazio = EOF; `read_exact` → `UnexpectedEof` | §2.4 | OK | `core.io.read_exact` (`n == 0` → `UnexpectedEof`); `core_io_completion.tn` l.149/203 | |
| P51.2.4.u3 | Provider NÃO reporta no-progress transitório como 0 | §2.4 | DEFERRED | sem provider | |
| P51.2.4.u4 | `Slice<T>` = inicializado; capacidade não-inicializada nunca vira `write Slice<u8>` | §2.4 | UNTESTED | probe b3: `IoWriteRegion` → `Slice<u8>` = E0301; sem teste negativo em `tests/` | |
| P51.2.4.u5 | Helper alocador toma `ByteLimit`; `.Limited` esgotado = falha distinta, nunca truncamento nem AllocError | §2.4 | OK | `ALLOC_IO` `ReadToEndError.{LimitExceeded,Alloc,Source}`; `alloc_io_read_to_end.tn` l.70 | Cap não representável (`try_cast<usize>` falha) → `LimitExceeded`: inalcançável em 64-bit, UNTESTED |
| P51.2.5.u1 | Buffer do chamador inacessível durante a operação; `len==committed`, `capacity` inalterada | §2.5 | OK | `read_buf`/`write_buf` em `ALLOC_IO`; `alloc_io_read_buf.tn`, `alloc_io_buffer.tn` | |
| P51.2.5.u2 | Prefixo só avança por prova do provider; código de aplicação NÃO pode abençoar memória | §2.5 / §5 linha 3 | DEVIATES | `ALLOC_IO` `IoWriteRegion.commit`/`IoByteBuffer.spare_capacity` são `trusted function` mas chamáveis de código não-trusted; probe `g10c/a1.tn` (check+run): `wr.commit(5)` fora de `trusted` → `b.len()==5`, imprime 5 | **ALTA**. E4001 só protege `raw_*`/`from_address` (check.rs:10744–10988), não chamada a função `trusted` |
| P51.2.5.u3 | Alocação estável durante o handoff | §2.5 | UNTESTED | `IoByteBuffer` sobre `Array<u8>`; sem teste de relocação | |
| P51.2.6.u1 | Import não cria provider/autoridade/IO | §2.6 | DEFERRED | "no surface yet" | |
| P51.2.7.u1 | Conjunto portátil `OpenOptions{read,write,append,truncate,create,create_new}` | §2.7 | OK | `STD_FS` `OpenOptions`; `fs_open_options.tn` | Design §4.4 mostra builder fluente (`.read(true)`...): não implementado (só struct) — não normativo na spec |
| P51.2.7.u2 | `truncate` exige `write` → `InvalidOptions` | §2.7 | OK | `OpenOptionsMethods.validate`; `fs_open_options.tn` caso 3 (`0011110`) | |
| P51.2.7.u3 | `append` exige `write` | §2.7 | OK | idem; caso 4 | |
| P51.2.7.u4 | `create_new` conflita com `truncate` | §2.7 | OK | idem; caso 5 | |
| P51.2.7.u5 | sem read/write/append é inválido | §2.7 | OK | idem; caso 6 | Cláusula `!append` é redundante (append já exige write) |
| P51.2.7.u6 | Validação antes da abertura de plataforma | §2.7 | UNTESTED | `validate` existe isolada; não há chamada de abertura | Spec admite ("fixes the rule and not its test") |
| P51.2.7.u7 | `create_new` = criação exclusiva | §2.7 | DEFERRED | sem provider | |
| P51.2.7.u8 | Extensão alvo-específica não altera flag portátil | §2.7 | DEFERRED | sem mecanismo de extensão | |
| P51.2.8.u1 | `Reader/Writer/ReadAt/WriteAt/Flush<E>` sem método genérico, despacho dinâmico via itable | §2.8 / 51C-R6 | PARTIAL | `CORE_IO` interfaces sem genéricos; `io_dispatch_boundary.tn` cobre só `Reader<IoError>.read_bytes`. Probe c1 (`Writer<IoError>` valor, run) → 3 | `Writer/ReadAt/WriteAt/Flush` como valor dinâmico sem teste no repo |
| P51.2.8.u2 | Superfície genérica `*_buf<B>` estática em `alloc.io` | §2.8 | OK | `ALLOC_IO` (`read_buf`, `write_buf` funções livres); `alloc_io_read_buf.tn` | |
| P51.2.8.u3 | Interface com método genérico não forma valor dinâmico: E2506 | §2.8 | OK | `ty/check.rs:2171`; `io_dispatch_generic_refused.tn` (`//~ ERROR E2506`) | Diagnóstico ocorre na *spelling do tipo* `G`, não "na formação do valor" |
| P51.3.u1 | Providers implementam, não bifurcam, `Reader/Writer/DecodeCodec`; erro composto só por `Result.map_error` | §3 | DEFERRED | sem provider | |
| P51.5.u1 | Rejeição de conversão implícita entre `IoError`/`DecodeError`/domínio de app | §5 | UNTESTED | tipos nominais distintos; sem teste dedicado | |
| P51.5.u2 | `parallel` com suspensão/IO opaco rejeitado; buffers sobrepostos rejeitados | §5 | DEFERRED | dono Fase 47; sem operação OS | |
| P51.7.1.u1 | `file.decode(.base64)` contextual: valor `.codec` | §7.1 | PARTIAL | `Codec` enum (`ALLOC_ENCODING`); `decode_all(.base64, …)`; `encoding_decode_all.tn` | Só one-shot; streaming barrado por E0301 (`codec_streaming_erased_refused.tn`) |
| P51.7.2.u1 | `try_cast<u16>(u8)` exato e estreitamento `try_cast<u8>` → `none` | §7.2 | OK | `tests/layers/cast_widen.tn`, `cast_narrow.tn` | Fase 52 |
| P51.8.I4a.u1 | Inventário base64/hex/utf16_le ambos os sentidos, estrito/canônico | §8, §6 | OK | `alloc_encoding_{base64,hex,utf16_le}.tn` + `.expected` = dígitos do banner (conferido) | |
| P51.8.I4.u1 | `decode_all`/`encode_all` ("all") processam todo o stream | §8 / rev 11–12 | UNVERIFIED | `drive_byte_decoder` chama `d.decode(output)` uma vez (stdlib.rs ~4905) | Nome sugere "tudo", código faz uma chamada; não verifiquei se `Decoder.decode` itera internamente |

## 2. Diagnósticos

| Código | Declarado na spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E5101 | §2.1, §5 | `driver/src/pipeline.rs` (~829) | `codegen.rs:entry_signature_is_validated` | OK (1 forma testada de 3) |
| E2506 | §2.8, §5 | `ty/src/check.rs:2171` | `io_dispatch_generic_refused.tn`, `interfaces/not_object_safe*.tn` | OK |
| E0301 | §7.1 (escape de valor erased) | `ty` (E0301 mismatch/escape) | `codec_streaming_erased_refused.tn` | OK (código de uso geral reutilizado) |
| E0306 | §7.1 (`.name` sem expectativa) | Fase 46 | fora do escopo | UNVERIFIED |
| E0002 | §7.1 (`as` não parseia) | parser | — | STALE: rev 7/8 de §7.2 diz "as não parseia"; `try_cast` é o caminho |
| E5004 | (ativação de extensão) | `ty`/resolve | probe b2 (`validate()` sem import de `OpenOptionsMethods`) | Órfão em relação à spec (não citado em Fase 51) |
| E50xx/E51xx (blocked) | "não alocados" (§5 fim) | — | — | DEFERRED; `docs/IMPLEMENTATION_PLAN.md:154` reserva E51xx |

Formas de 51B/51D/51A-provider (FsRoot, Command, IoProvider...) não existem na stdlib; uso → E0201 "cannot find value" (probe g10c/b1). Não há forma aceita-mas-bloqueada silenciosa **exceto** o item abaixo.

## 3. Verificação do banner

| Afirmação | Veredicto |
|---|---|
| "Partial ... rev 14 writes 51C-R6 with `io_dispatch_boundary.tn`, generic refusal as E2506" | Verdadeira (testes existem; cobre só `Reader`) |
| "§7.3 materialization defect Fixed ... `interface_value_write_local.tn`, `..._read_projection.tn`, `..._write_projection.tn`" | Verdadeira — arquivos em `tests/interfaces/` (não `tests/layers/`); diferenciais em `codegen.rs:2585/2636` |
| rev 2: `ProcessContext`, 3 handles, E5101, `process_context_differential` `7` | Verdadeira |
| rev 3: `FsError`(2 arms), `OpenOptions`, `fs_open_options_differential` `0011110` | Verdadeira (`.expected` = 0011110) |
| rev 4: "the three rules with no surface ... recorded as binding the provider increment" | Verdadeira |
| rev 5–7: base64/hex/utf16_le + dígitos de differential | Verdadeira (`.expected` bate) |
| rev 7: "unblocked by Phase 52's 52B widening slice" | Verdadeira (cast_widen/cast_narrow existem) |
| rev 13: "specified set is landed" | PARCIAL: §2.5 "application code MUST NOT bless memory" é regra do ready-set e NÃO está imposta (P51.2.5.u2) |
| rev 12: "write self extension on interface-value receiver never resolves" | Não verificável (existe `extension_receiver_interface_value.tn`; não auditado) |
| `docs/plans/CHANGELOG.md` entrada para rev 14 | Verdadeira (l.169) |

## 4. Design ↔ spec

- **Lacunas de spec:** Design §4.4 builder fluente `fs.open_options().read(true)…open()` não tem regra; Design §6.2 nomes `read`/`write` (spec §2.8 usa `read_bytes`/`write_bytes`, documentado em `CORE_IO`); Design §13/§15 (testes obrigatórios de confinement/processo) sem regra por serem bloqueadas.
- **Conflito de IDs:** Plan `P51-09` = "Project JSON/build spelling para `scope_path`" (OPEN); spec §6/banner `P51-09` = "spelling `file.decode(.base64)`". Mesmo ID, assuntos distintos. A questão do `scope_path` do Plan fica sem linha na spec (§6 não lista). Classe spec-defect.
- **Plan P51-13/20 vs spec:** consistentes (blocked).
- **Plan §4 "WriteAt em append → InvalidMode":** sem regra normativa na spec (nem superfície; `FsError.InvalidMode` declarado mas nunca produzido — teste mostra apenas que o `match` o trata).
- **Decisões abertas:** P51-08/09(plan)/10/11-R1/12/13/15/16/17/20 abertas e ainda sem código assumindo resposta, exceto: `FsError` contém `InvalidMode` sem emissor (assume parte do Design §6.5).

## 5. Qualidade da spec (0/1/2)

| Item | Nota | O que falta |
|---|---|---|
| modelo de dados concreto | 1 | `FsError` explicitamente não fechado (L3); handles opacos |
| algoritmo por pass | 1 | E5101 e dispatch sem algoritmo por estágio |
| exemplo trabalhado | 1 | só snippet `.Less`; sem fonte→HIR→MIR |
| tabela de erros | 1 | só E5101/E2506; demais "não alocados" |
| interfaces entre estágios | 1 | "who emits E5101" só no pipeline do driver |
| critérios de aceite | 1 | §8 trace por nome de teste; §2.5 "MUST NOT bless" sem critério testável (e não imposto) |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Severidade | Dono |
|---|---|---|---|---|
| Chamada a `trusted function` (`IoWriteRegion.commit`, `IoByteBuffer.spare_capacity`) aceita em código não-trusted; `commit(n)` sem escrita expõe bytes não inicializados em `bytes()` | impl-defect | P51.2.5.u2, §5 linha 3 | **alta** | ty (E4001 estendido a chamadas de `trusted`) / alloc.io |
| Handles `FileSystemAuthority/ProcessAuthority/EnvironmentView/ProcessContext` fabricáveis por qualquer importador | impl-defect (L1 documentado) | P51.2.1.u8 | média (inerte até haver provider) | stdlib std.* / Fase 51 I2 |
| ID `P51-09` com dois significados (Plan × spec) | spec-defect | §6 | média | docs/plans fase 51 |
| E5101 testado só na forma `i32`; 2 params e tipo homônimo sem teste | test-missing | P51.2.1.u1 | baixa | driver tests |
| Dispatch dinâmico de `Writer/ReadAt/WriteAt/Flush` sem teste | test-missing | P51.2.8.u1 | baixa | tests/layers |
| `Codec`/`decode_all` nome vs. semântica (uma chamada de `decode`) | UNVERIFIED | P51.8.I4.u1 | baixa | alloc.encoding |
| Lint "contexto não é parâmetro de lib" ausente | impl-defect | P51.2.1.u4 | baixa | lint |
| `FsError.InvalidMode` declarado sem emissor | design-open | §4 | baixa | Fase 51 51B |

## 7. Dados de conversão para o formato v2

- **Mover para `docs/status/phase-51.md`:** todo o banner (linhas 3–4: revs 2–14 em prosa), §6 "Landed declarations"/"Limitations L1–L3", §7.3 inteiro (defeito já corrigido — registro histórico), §8 tabela de incrementos e "ready-set audit", §9 checklist.
- **Mapa para regras não-OK:**
  - P51.2.5.u2: estágio *typeck* → `crates/ty/src/check.rs` (E4001 em ~10744–10988 cobre só `raw_*`); precisa de marca "callee é `trusted`" no `fn_sigs`/`method_calls` e consulta do contexto `trusted` do chamador; tipos: `ty::TyKind`, `checked.method_calls`; criar novo código (ex.: reuso de E4001) para "chamada a função `trusted` fora de fronteira trusted".
  - P51.2.1.u8: alvo `crates/resolve/src/stdlib.rs STD_FS/STD_PROCESS/STD_ENV`; falta mecanismo de construtor não-público ou campo-provider.
  - P51.2.8.u1: só falta teste.
- **Exemplo trabalhado sugerido:** `tests/layers/process_context.tn` (fonte → E5101 gate em `pipeline.rs` → `EntryContext` em `codegen-c/runtime.rs:130`).
- **Incógnitas:** representação do provider (INTERNAL) e como `trusted` será gate de chamada sem quebrar stdlib que o usa em ~57 declarações (`tn lint trusted`).

## Não auditado

Design §§5, 9–13 (blocked, sem código); `core_io_copy_into`/`alloc_io_buffered` além de existência; `extension_receiver_interface_value.tn`; E0306; execução de `tn test` (linha de base 966/0 assumida).
