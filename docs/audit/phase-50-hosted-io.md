# Auditoria — Phase 50, área E: fronteira hospedada (§6: panic/formatação, sem trabalho em import, core.io/core.encoding, alloc.io/alloc.encoding, alvos)

Spec: §6.1–§6.4 (linhas 821–986), §9.1 (linhas I/O), §9.5#19–#20, §8.4 P50-08-R4/R6, P50-09-R1…R6.
Código (`crates/resolve/src/stdlib.rs`): `CORE_IO` l.5246, `CORE_ENCODING` l.5487, `ALLOC_IO` l.3042, `ALLOC_ENCODING` l.3699, `STD_IO/FS/ENV/PROCESS/CONTEXT/TIME/SYNC/THREAD/NET` l.5049–5216; formatação `crates/ty/src/check.rs:6569-6702` (E0313).
Testes `.tn`: `tests/layers/{core_io_*,core_encoding_*,alloc_io_*,alloc_encoding_*,encoding_*,io_dispatch_*,codec_streaming_erased_refused,fs_open_options,std_*,write_arg_places,projected_place_by_ref,core_slice_len,slice_tail}.tn` (≈60 arquivos), `tests/strings/*.tn` (3). Rust: `crates/driver/tests/codegen.rs` (diferenciais citados no banner).
Sondas: f1/f2/f3 (print/panic/interpolação), análise de `std.io`/`std.fs`.

## 1. Inventário

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P50.6.1.1 | Falha recuperável = `Result`; sem unwinding | §6.1 | OK | por construção; `tn_default_abort` | |
| P50.6.1.2 | `panic` = abort, sem destrutores, sem API de handler | §6.1 | DEFERRED | sonda f2: `panic("boom")` → E0201 `cannot find value panic`; P50-08-R4 "panic source form's lowering" restante | forma-fonte não aceita (diagnóstico de nome desconhecido), coerente com spec; mas §9.1 linha "`panic` aborts without unwinding … Accepted" é inverificável |
| P50.6.1.3 | Falha de alocação infalível aborta; `try_*` retorna `Err` | §6.1/§5.9 | UNTESTED | `allocate_or_abort` → `tn_default_abort`; nenhum teste dispara o caminho | |
| P50.6.1.4 | Formatação v1 = interpolação + `print`; sem `Display`/`Debug`/`ToString`/`core.fmt` | §6.1, §9.5#15 | OK | sonda a6 (`Display` → E0202); `tests/strings/template_*.tn` | `core.fmt`/`alloc.fmt` não sondados |
| P50.6.1.5 | Valor sem forma textual: E0313 | §6.1, §9.5#15 | PARTIAL | `check.rs:6702`, unit `check.rs:17867`; **sem `.tn`** (`rg ERROR E0313 tests` vazio). Sonda f1: `print(p)` com `p` struct passa em `tn check` e falha no backend LLVM com **E0801** "cannot print this type"; interpolação `${p}` imprime `{ x: 1 }` | `print(composite)` aceito pelo checker, rejeitado só no codegen (Phase 07/08 dono); spec §6.1 diz "`print` frozen surface" |
| P50.6.2.1 | Imports sem trabalho/bootstrap oculto | §2.4/§6.2 | UNTESTED | nenhuma lógica de init em import; `check_*` não tem critério (ver E5003 na área A) | |
| P50.6.3.1 | `core.io` sem referência a `alloc`/`std` | §6.3.1/§6.3.4 | OK | `CORE_IO` importa só `core.result`; E5001 aplicado ao grafo; `alloc_uses_core.tn`, `core_only.tn` | |
| P50.6.3.2 | `alloc.io` depende de `core.io` + alloc; `alloc.encoding` de `core.encoding`/`core.io`/`alloc` | §6.3.4 | OK | imports em `stdlib.rs:3043-3046`, `3700-3712` | |
| P50.6.3.3 | `Reader<E>`/`Writer<E>` com métodos `read`/`write` | §6.3.2 | DEVIATES | `CORE_IO`: `read_bytes`/`write_bytes` ("`read`/`write` são qualificadores reservados"); comentário local e banner admitem | spec não emendada; renomeação "pura" segundo o banner. Todo provider da Phase 51 herda o nome |
| P50.6.3.4 | `*_vectored` com **default** (chama `read`/`write` repetidamente) | §2.5, §6.3.1, §6.3.2 | DEVIATES | `CORE_IO` declara `read_vectored`/`write_vectored`/`read_at_vectored`/`write_at_vectored` como **membros obrigatórios** (default de interface genérica falha em codegen, E0801) | implementador precisa escrever os 4; "default vectored methods" prometido em §2.5 ausente |
| P50.6.3.5 | `ReadAt`/`WriteAt` com `read self` | §6.3.2 | OK | `CORE_IO` l.5293-5300; `core_io_protocols.tn` | |
| P50.6.3.6 | Protocolos base object-safe e usáveis como valor dinâmico para `E` concreto | §6.3.2 | OK | `tests/layers/io_dispatch_boundary.tn`; `io_dispatch_generic_refused.tn` (forma genérica recusada) | |
| P50.6.3.7 | `read` de buffer não-vazio retornando 0 = EOF; provedor nunca devolve 0 transitório | §6.3.2 | UNTESTED | regra de contrato de provedor; `read_exact` trata 0 como `UnexpectedEof` (`core_io_completion.tn`) | |
| P50.6.3.8 | `IoError{Interrupted,Unsupported,Other}`; `DecodeError`/`EncodeError`; `*Error<E>` com `Source(E)` | §6.3.3 | OK | `CORE_IO`/`CORE_ENCODING`; `core_io_completion.tn` | `std.io` declara **outro** `IoError { code: i64 }` (struct), colidindo em nome (ver P50.6.3.14) |
| P50.6.3.9 | `read_exact`/`write_all`/`read_at_exact`/`write_at_all` sem alocação | §6.3.1/§6.3.3 | OK | `CORE_IO` l.5319–5400; `core_io_completion.tn` | |
| P50.6.3.10 | `copy_into` primitiva sem alocação; domínios em braços separados | §6.3.1/§6.3.3 | OK | `CopyIntoError<RE,WE>` l.5419; `core_io_copy_into.tn` | |
| P50.6.3.11 | `alloc.io`: `IoBuffer`/`IoBufferMut`/`IoWriteRegion` (commit só `trusted`), `read_buf` sem zero-fill, `write_buf`, `read_at_buf`, `write_at_buf`, `copy_to`, `read_to_end`, `read_all`, `BufReader`/`BufWriter` | §6.3.1 | OK | `ALLOC_IO` l.3059–3590; `alloc_io_{buffer,buffered,read_buf,read_to_end,read_all_copy_to}.tn` | v1 `read_buf` genérico com fallback que inicializa a região (banner) — "sem zero-fill" só no caminho nativo |
| P50.6.3.12 | `commit(written)` fora de `trusted` rejeitado; só bytes provados avançam | §6.3.1, §9.5#19 | UNTESTED (negativo) | `IoWriteRegionAccess` (`stdlib.rs:3083`) é interface com `as_raw_parts`/`commit` `trusted`; sem `//~ ERROR` afirmando E4001 para chamada de `commit` por código seguro | e campos de `IoWriteRegion`/`ReadBuffer` são públicos (ver área D G-D3) |
| P50.6.3.13 | `read_to_end` com cap → `LimitExceeded`, nunca truncamento; `Source(e)` preservado | §6.3.3 | OK | `alloc_io_read_to_end.tn`; `ReadToEndError` | O(n) por byte (`try_push` por byte), P51-11-R3 |
| P50.6.3.14 | Provedores `std.*` consomem os protocolos, não declaram os seus (sem fork) | §6.3.5, §9.2 | PARTIAL | `STD_IO`: `export struct IoError { code: i64 }` — tipo de erro **próprio** sob o mesmo nome do enum `core.io.IoError`; `STD_FS` só tem `FsError`/`OpenOptions`/`FileSystemAuthority` (sem `File`/`Reader` impl); `STD_TIME`/`STD_THREAD`/`STD_NET` placeholders | `std.io.IoError` é um resíduo pré-P50-09; nenhum teste/diag o impede |
| P50.6.3.15 | Erros compõem só por `Result.map_error`; nada de conversão implícita | §6.3.3, §9.5#20 | OK | E0317 em `else return` com tipos de erro incompatíveis (`tests/result/try_else_incompatible.tn`) | específico `IoError`→app não testado |
| P50.6.3.16 | `core.encoding`: `DecodeCodec<E,D>`/`EncodeCodec<E,D>`, `DecodeStep`/`EncodeStep`, status, domínios `Bytes`/`Utf8Text`, motores sem alocação | §6.3.1/§6.3.2 | OK | `CORE_ENCODING` l.5487–5640; `core_encoding_{protocols,engine}.tn` | |
| P50.6.3.17 | Domínio `D` é restrição estática: decoder `Utf8Text` nunca expõe UTF-8 malformado | §6.3.2 | PARTIAL | `D` não é verificado pelo compilador (parâmetro fantasma); a garantia é do `Utf8Decoder` (`alloc_encoding_utf8.tn`) | nenhuma regra impede `Utf8Decoder`-like implementando `DecodeCodec<E, Utf8Text>` sem validar |
| P50.6.3.18 | `Decoder<R,C>`/`Encoder<W,C>` em `alloc.encoding`; adaptadores built-in; `.decode(.codec)` fluente | §6.3.1 | PARTIAL | `Decoder`/`Encoder`, `Utf8*`, `Base64*`, `Hex*`, `Utf16Le*`, `Codec`, `decode_all`/`encode_all` (`stdlib.rs:3723–5049`); streaming `decode(.codec)` = **E0301** (`codec_streaming_erased_refused.tn`) | streaming é o resíduo declarado (P51-09) |
| P50.6.3.19 | Estado-adaptador: janela compactada, `final` = fim do stream | §6.3.2 | OK | `alloc_encoding_window.tn`, `alloc_encoding_utf8.tn` | |
| P50.6.4.1 | Facility `std` indisponível no alvo = E5005 | §6.4/§2.6 | OK | ver área A | |
| P50.6.4.2 | Provedor sem operação opcional reporta `IoError.Unsupported` | §6.3.4 | UNTESTED | nenhum provedor real existe | |

## 2. Diagnósticos

| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E0313 | §6.1 (Phase 03) | `check.rs:6702` | só unit Rust (`check.rs:17867`) | UNTESTED em `.tn` |
| E5001/E5002 para I/O | §6.3.4 | `layers.rs`, `stdlib.rs` | Rust (área A) | OK |
| E0301 (adaptador streaming) | §8.4 P50-09-R3 | `check.rs` | `codec_streaming_erased_refused.tn` | OK (órfão na tabela §7) |
| E0801 (`print` composite, default genérico) | — | backend | — | órfão: erro de backend usado como "diagnóstico" de limitação |

## 3. Banner (I5 e §8.4 P50-09)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "`Decoder`/`Encoder` land (rev 71) … both backends `551151133039`" | não verificável aqui (suíte); código e teste existem | `alloc_encoding_adapters.tn/.expected` |
| "rev 73 `Utf8Decoder` … `final` means the stream's end" | verdadeira | `alloc_encoding_utf8.tn` |
| "rev 74 `read_line`/`read_all` over `ByteLimit`, `DecodeTextError<E>`" | verdadeira | `stdlib.rs:4176`, `alloc_encoding_text.tn` |
| "P50-09-R3 closed for the one-shot spelling … streaming unreachable E0301" | verdadeira | `encoding_decode_all.tn`, `codec_streaming_erased_refused.tn` |
| "`Reader<E>`/`Writer<E>` v1 spelling `read_bytes`/`write_bytes`" | verdadeira, mas **§6.3.2 e §2.5 não foram emendadas** | `CORE_IO` |
| "P50-09-R6: Phase 51 docs revised" | verdadeira (docs); não auditado aqui | — |
| "further codecs (base64, locale) remaining" (rev 73) | STALE | `Base64*`, `Hex*`, `Utf16Le*` existem (`alloc_encoding_base64.tn`, `alloc_encoding_hex.tn`, `alloc_encoding_utf16_le.tn`) |

## 4. Design ↔ spec
Ver relatório de design. Sem conflito novo; Phase 51 Design §2 (IoBuffer em `core.io`) é supersedido por §6.3.1 (registrado).

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| Modelo de dados | 2 | enums/structs completos |
| Algoritmo | 1 | `read_exact`/`write_all` descritos por nome; laço de `copy_into` e política de `Interrupted` ausentes |
| Exemplo trabalhado | 1 | nenhum fonte→execução |
| Tabela de erros | 2 | |
| Interfaces | 2 | grafo §6.3.4 claro |
| Critérios | 1 | "accepted" sem saída esperada; muitos casos §9.1 só provados por diferencial Rust |

## 6. Gaps

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| G-E1 `read`/`write` → `read_bytes`/`write_bytes` e vectored sem default; spec §2.5/§6.3.1/§6.3.2 não emendada | spec-defect | P50.6.3.3/4 | média | spec + Phase 51 |
| G-E2 `std.io.IoError{code:i64}` coexiste com `core.io.IoError` (enum) | impl-defect (resíduo) | P50.6.3.14 | média | stdlib/Phase 51 |
| G-E3 `print(struct)` passa no checker e falha no backend (E0801) | impl-defect | P50.6.1.5 | média | Phase 07/08 |
| G-E4 `D` do codec é parâmetro fantasma; `Utf8Text` não é imposto | spec-defect | P50.6.3.17 | baixa | spec |
| G-E5 sem teste negativo p/ `commit` fora de `trusted`, E0313 em `.tn`, abort path | test-missing | P50.6.3.12, 6.1.5, 6.1.3 | baixa | 2026-11-01 |
| G-E6 `read_to_end` O(n) por byte | perf | P50.6.3.13 | baixa | P51-11-R3 |

## 7. Dados v2
- Status → `docs/status/phase-50.md`: "**Implementation (2026-09-29)**" de §6.3.2, o parágrafo "Consumer-side follow-up … Landed (docs-only)" de §6.3.5, o ledger P50-09-R2 inteiro (revs 67–74).
- Mapa: protocolos `CORE_IO`; wrappers `ALLOC_IO`; codecs `ALLOC_ENCODING`; `E0313` em `ty::check::classify_textual_form`.
- Incógnita: spelling definitivo de `read`/`write` (lexer raw identifier vs. renomeação); default de método em interface genérica (E0801) — dono Phase 27/24.
- Não auditado: corpo dos algoritmos `BufReader`/`BufWriter`, política de `Interrupted`, bytes exatos dos codecs Base64/Hex/Utf16, `std.sync`/`std.thread` (Phase 51/47).
