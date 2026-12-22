# Auditoria de design — Phase 51 (rev 5)

Design: `docs/design/typednative_phase_51_os_filesystem_process_library_rev5.md` (2570 linhas). Destinos: `adotada→<regra>` | `superada` | `não adotada` | `aberta`. Regras = `docs/audit/phase-51.md` §1. Leitura por cabeçalhos + §4.4; demais seções classificadas pelo que spec/Plan declaram e pelo código verificado.

| Seção do design | Decisão | Destino | Observação |
|---|---|---|---|
| §1 Goals / non-goals | Sem `IoProvider.current()`, paths ≠ capabilities, sem efeito em import | adotada→P51.2.1.u5, P51.2.6.u1 | Verdade por ausência de superfície |
| §2 / §2.1 Arquitetura, `Result.map_error` | Composição de erro explícita; `Reader<E>` com parâmetro de tipo | adotada→P51.3.u1 (via Fase 50 §6.3) | Plan §10 registra o alinhamento |
| §3.1 `ProcessContext` bootstrap | Contexto só pelo entry point | adotada→P51.2.1.u1–u3 (E5101) | Design não nomeia E5101; código/spec sim |
| §3.2 Capturar autoridade na criação | Recurso carrega provider | aberta (DEFERRED, sem provider) | P51.2.1.u6; L1 handle fabricável |
| §3.3 Efeitos estáticos vs. despacho runtime | `MaySuspend`+`OpaqueIO` fixos | aberta | P51.2.3.u1; efeito sem superfície |
| §3.4 Lifecycle/cancelamento | `Submitted→Completed/Failed` + `CancelRequested` | aberta | P51-17 "CLOSED" no Plan mas sem regra na spec nem Fase 47 |
| §3.5–3.6 Execução neutra, capacidades por alvo | tabela por alvo | aberta | P51-08 |
| §4.1 `scope_path` | local definido em build, sem autoridade | aberta | Plan P51-09 (ID colide com spec P51-09 = codec spelling) |
| §4.2 Source location | constante do compilador distinta | não adotada | sem regra nem código |
| §4.3 API única, autoridade por receiver | `FsScope` | aberta | blocked 51B |
| §4.4 `OpenOptions` | struct portátil + validação antes do open; builder fluente `.read(true)...open()` | adotada→P51.2.7.u1–u5 (struct+validate); builder `não adotada` | Só struct+`validate`; builder e `open_options()` inexistentes |
| §5.1–5.4 Roles, confinamento, backends, matriz | `FsRoot` fail-closed, gate `has_secure_fs_root` | aberta | P51-10/16 |
| §5.5–5.7 Paths não-UTF-8, propriedades, metadata | bytes de path | aberta | |
| §6.1 `ByteLimit` | explícito, limite ≠ OOM | adotada→P51.2.4.u5 | `CORE_IO.ByteLimit`, `ReadToEndError` |
| §6.2 Protocolos cursor emprestados | curto, `0`=EOF | adotada→P51.2.4.u1–u2 | Nomes `read_bytes/write_bytes` (desvio de spelling registrado) |
| §6.3 `IoBuffer`/`IoWriteRegion` handoff | região opaca, `commit` só trusted | adotada→P51.2.5.u1; `u2` DEVIATES | `commit` chamável de código não-trusted (gap alta) |
| §6.4 Algoritmos de completude | `read_exact`, `write_all`... | adotada→P51.2.4.u2 | Fase 50 |
| §6.5–6.6 Posicional | `ReadAt/WriteAt`; `WriteAt` em append → `InvalidMode` | parcial: interfaces adotadas; regra append `aberta` | `InvalidMode` sem emissor |
| §6.7 Vetorizado por defaults | métodos default | superada por Fase 50 spelling | defaults declarados como membros obrigatórios (E0801) |
| §6.8 Dispatch estático/dinâmico | não-genérico dinâmico, `*_buf<B>` estático | adotada→P51.2.8.u1–u3 | |
| §6.9 Fast path (copy) | otimização | aberta (deferred) | |
| §6.10 Lending iteration | buffer reuse | aberta (DEFERRED P51-11-R3) | |
| §7 One-shot FS helpers | `read_to_end`-style result | aberta | P51-11-R1 |
| §8.1–8.5 Codecs / finalize | contratos incrementais, fluente `.decode(.base64)` | adotada→P51.8.I4a.u1, P51.7.1.u1 (one-shot); streaming `aberta` | E0301 barra streaming |
| §9–§12 Concorrência, `task_scope`, efeitos, exemplos | | aberta | P51-12; depende Fase 47 |
| §13 Process (Command, Stdio, lifetime, output) | | aberta | P51-13/20; `std.process` só `ProcessAuthority {}` |
| §14 Escopo MVP / diferidos | listas 51A–51D | adotada (como fronteira) | §14.5 deferido |
| §15 Testes obrigatórios | confinamento, I/O, cancel, encoding, process | parcial | §15.2/§15.4 cobertos por tests/layers; §15.1/15.3/15.5 sem superfície |
| §16 Mudanças cross-phase | registrar | aberta | |
| §17 Freeze set / gates | itens 1–42 | parcial | item 1 e 7 adotados; item 7 teste só direto |
| §18 Notas de pesquisa | não normativo | n/a | |

**Conflitos:** (1) Design §6.2 chama métodos `read`/`write`; spec adota `read_bytes`/`write_bytes` (palavras reservadas). (2) Design §4.4 mostra builder fluente; spec §2.7 só fixa o conjunto de flags. (3) Spec §0 diz "this document is authoritative; Design amended in the next revision" — nenhuma emenda ao Design vista.
