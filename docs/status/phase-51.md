# Phase 51 — OS, Filesystem, I/O & Process Library — estado de implementação
> Spec: [`phase-51-os-filesystem-process-library.md`](../plans/phase-51-os-filesystem-process-library.md) · Revisão vigente: banner da spec (frozen) · Auditoria: [`docs/audit/phase-51.md`](../audit/phase-51.md) (2026-10-11)

## 1. Estado

Classe (do banner): **Partial**.

### Matriz de integração em Windows e Linux com glibc

Execute `python scripts/test_phase51.py --release` na raiz, com Cargo e Clang
no PATH e o ambiente MSVC carregado no Windows. O script reutiliza os
executáveis do Cargo para rodar as 19 suítes `os_*.rs` e comparar a saída de
`std_cli_parser.tn` com o arquivo `.expected` nos quatro perfis LLVM. O host
também roda os testes nativos selecionados de `runtime-c` uma vez por comando.

- `--release` seleciona os binários Rust. Para restringir os programas
  TypedNative a um perfil, combine por exemplo `--opt O2 --mode no-gc`.
  Sem filtros, a matriz cruza `-O0` e `-O2` com GC e sem GC. O teste longo
  `process_stress` continua opcional com `--stress`.
- `python scripts/test_phase51.py --release --qemu` executa as mesmas
  suítes do driver e a CLI em uma única VM Ubuntu x86-64. É preciso ter
  o alvo Rust `x86_64-unknown-linux-gnu` e um linker GNU configurado
  para ele. Use `--home` ou `TN_VM_HOME` para indicar a instalação local
  do QEMU (padrão `target/tls-toolchain/linux-vm`), com a imagem-base,
  kernel e os pacotes Ubuntu de Clang e dependências já disponíveis em
  `net-gate/ubuntu/packages`. O compilador Linux executa dentro da VM.
  A camada dos testes é removida ao encerrar. Cada perfil precisa confirmar
  todas as suítes e a CLI, além do encerramento bem-sucedido da VM.
- O workflow [process-net-linux.yml](../../.github/workflows/process-net-linux.yml)
  executa a matriz nativamente em cada sistema.

Na validação local de 2026-12-21, os quatro perfis passaram no Windows
x64 e no Ubuntu 24.04.5 com glibc 2.39 em QEMU. Foram 19 suítes e uma
comparação de saída da CLI por perfil e sistema. Os 15 testes nativos do
Windows passaram. No Linux, validamos também `async_events` separadamente
nos quatro perfis. Esta rodada não incluiu o estresse opcional.

### Validação da rev 90 — FS e processos (2026-12-13)

Os três P0 de FS e processos foram validados em Windows x64 e Linux x86-64.
A classificação geral da fase continua **Partial**. O histórico abaixo registra
a cobertura disponível em cada revisão.

| Verificação por modo de memória | Windows | Linux |
|---|---|---|
| Integração do driver, 19 suítes | 23 execuções e um teste de diagnósticos | 23 execuções na VM e diagnósticos verificados no host para o alvo Linux |
| Empréstimos inválidos de filhos e streams | 11 casos rejeitados | 11 casos rejeitados |
| Estresse de subprocessos | 1.000 filhos sequenciais e 32 pipelines concorrentes | 1.000 filhos sequenciais e 32 pipelines concorrentes |
| Ciclo de vida nativo | Contagem de handles estável | Contagem de descritores estável e nenhum filho pendente |

- Executamos os casos com GC e com `--no-gc`. No Linux, os programas e o
  harness foram compilados de forma cruzada e executados no QEMU com
  kernel Alpine 6.18.60 e musl. O teste negativo compara as linhas e os
  códigos E1101/E5410 sem executar o programa inválido. No Windows passaram
  também os 15 testes nativos selecionados pelo script. No Linux o teste
  nativo adicional executado foi `os_spawn`.
- Corrigimos a herança acidental de descritores no Linux. A criação de
  pipes usa `pipe2(O_CLOEXEC)` e a duplicação de streams de arquivo usa
  `F_DUPFD_CLOEXEC`. Uma execução concorrente não deve manter o pipe de
  outro filho aberto. A remoção de uma variável também volta a terminar
  o vetor de ambiente com NULL antes da busca no PATH e do `execve`.
- `os_spawn` abandona tarefas de criação antes de aguardar e após a conclusão
  sem consumir o resultado. Em seguida, lança 32 filhos antes de recolhê-los.
  `os_stress.tn` valida stdout e stderr byte por byte com um consumidor
  lento, saída antecipada e cancelamento com saída parcial. A suíte regular
  cobre falha intermediária, deadlines, limites, EOF e grupos gerenciados.
- Para reproduzir no host nativo com Cargo, Python 3 e Clang, execute
  `python scripts/test_phase51.py --stress` na raiz. O padrão cobre ambos
  os modos. Use `--mode gc` ou `--mode no-gc` para selecionar um deles.
  O estresse é opt-in para não criar milhares de processos a cada teste local.

A criação nativa em andamento e a coleta final ainda podem exceder o
deadline. A espera por prontidão e as medições de custo permanecem no
[backlog de subprocessos](subprocess-backlog.md). Esta validação não inclui
macOS nem estabelece garantias de latência.

### Histórico de implementação

- **Rev 90 (2026-12-13, §2.52)** — o compilador rastreia empréstimos
  dos streams do filho e da visão entregue a Command.run, inclusive
  durante operações suspensas. Esperas sem limite fecham stdin antes
  de aguardar. Esperas limitadas preservam o filho quando interrompidas.
  No Windows, uma leitura pendente que reserva a cota do pipe permite
  uma tentativa de escrita sem bloqueio.
  - Windows — 23 testes em 19 suítes por modo e o teste de captura e
    pipelines em ambos os modos, 406 testes de analyses e 12 do runtime.
    O teste de compilação rejeita 11 casos de empréstimo inválido.
    Validação Linux posterior registrada acima.
  - Regressão corrigida em `os_walk` — o teste usa o fluxo original
    `match (root.walk(...))` com `Ok(started)` e `let write w = started`.
    O MIR mantém o endereço do conteúdo emprestado até o último uso do
    acesso derivado. O `Result` descarta o estado atualizado do `Walker`.
    O teste passou no Windows com e sem GC. As regressões do compilador
    em `tests/patterns/payload_reborrow_*` cobrem realocação, descarte,
    guardas, projeções e a rejeição de movimento prematuro do dono.

- **Rev 89 (2026-12-13, §2.51)** — consulta de permissões por handle e
  caminho confinado, composição de modos Unix e validação de bits.
  `std.env.arg_as<T>`, `arg_or<T>` e `var_or<T>` usam a mesma conversão
  estrita de `var_as<T>`. Valores padrão só cobrem ausência.
  No Windows passaram os seis testes de integração de FS e ambiente e
  a comparação de std_cli_parser com a saída esperada nos dois modos de
  memória. Seis testes nativos passaram. A aplicação dos modos POSIX
  foi validada na matriz Linux da rev 90.
  [Backlog de subprocessos](subprocess-backlog.md).

- **Rev 88 (2026-12-13, §2.50)** — execução e captura async, pipes,
  espera de filhos, encerramento gracioso e sinais em `std.process`.
  A criação usa worker. O executor observa sinais e a saída do processo
  no Windows. Pipes Windows, saída de processos Linux e pipelines ociosos
  usam nova tentativa temporizada de 1 ms. No Linux os pipes individuais
  usam poll. O encerramento fecha stdin, solicita SIGTERM no Linux e
  escala após a tolerância definida. A criação nativa em curso e a
  coleta final podem ultrapassar o prazo.
  - Validação no Windows com GC e sem GC — cinco regressões por modo
    em os_env_exact, os_pipe, os_process e os_signal, além da captura
    estruturada que compila e roda nos dois modos. Nove testes nativos
    passaram, incluindo async_runtime. Falta executar no Linux.

- **Rev 87 (2026-12-13, §2.49, Windows)** — captura bidirecional com
  `Command.builder`, `Pipeline`, `PipeBindings`, `run_piped` e `try_wait`.
  A execução síncrona alterna transferências limitadas nos pipes existentes.
  Sem progresso, espera até 1 ms antes de voltar a verificar os streams e
  processos. A criação nativa de um filho em andamento é síncrona.
  O cancelamento é observado entre lançamentos e enquanto os pipes são atendidos.
  A limpeza interrompe e recolhe os filhos iniciados em caso de falha.

  - Driver (`os_process`, `os_pipe`, `os_signal`, `os_env_exact`) — cinco
    regressões por modo e o teste `structured_capture_and_pipelines`, que
    compila e executa os dois modos em uma única invocação. O exemplo do
    manual também passou com GC e com `--no-gc`.
  - Runtime (`os_pipe`, `os_process`, `os_signal`, `process_env`) — oito
    testes passaram. A cobertura inclui fechamento e cancelamento.
  - A rev 88 amplia esta etapa. Ainda falta validar no Linux.


- **Rede Linux (2026-12-03, validada):** na fonte `c915805b` mais a correção portátil do harness DNS, std.net/TLS passa61/61 testes (38 públicos,22 nativos,1 de provider); corpus2406/0 e codecs16/16 em O0/O2 com GC e sem GC. `CacheCheckFailed` em runtime-c/net_dns vinha do caminho Windows de CARGO_MANIFEST_DIR gravado no teste; os mesmos fontes C agora são materializados no Scratch, preservando os cinco modos e limites. Nenhuma mudança no resolver, API ou classificação da fase. [Evidência](net-linux-validation.md).

- **Rev 64 (2026-12-04, implementada pela Phase 58 rev 2):** §2.9 item 5 deixa de adiar o relógio de parede: `std.date.now()` e `local_zone()` (Phase 58) são leituras ambientes com a classificação de `Instant.now()`; campos de calendário e fusos passam à Phase 58.
- **Rev 63 (2026-12-04, implementada; verificada no Windows e no Linux WSL2):** `std.os.unix`: `DirUnix.open_with_permissions(path, mode, permissions)` (§2.48; fecha OPEN-FSX-Q2, adaptando `OpenOptionsUnix.mode(u32)` porque `OpenOptions` saiu na rev 52); runtime `tn_os_open_mode` (`openat` com o modo no POSIX; `Unsupported` no Windows). Teste `crates/driver/tests/os_fs_unix_mode.rs`. Controle negativo (rodado, revertido): sem a guarda do Windows a resolução do caminho roda antes e o teste falha.
- **Rev 61 (2026-12-04, implementada; verificada no Windows):** `Dir.hard_link(existing, new_path)` (§2.46); runtime `tn_os_hard_link` (`FileLinkInformation` no Windows, `linkat` no POSIX). Teste `crates/driver/tests/os_fs_hardlink.rs` (os dois nomes alcançam o mesmo arquivo; remover o primeiro mantém o arquivo; destino existente, diretório, origem ausente, destino acima da raiz, o link e um caminho através dele são recusados sem criar nada). Sem execução em Linux.
- **Rev 60 (2026-12-04, implementada; verificada no Windows):** `File.lock`/`try_lock`/`unlock` com `LockKind { SharedLock, ExclusiveLock }` (§2.45); runtime `tn_os_lock` (`LockFileEx`/`UnlockFileEx` no Windows, `flock` no POSIX). Teste `crates/driver/tests/os_fs_lock.rs` (dois handles do mesmo arquivo: exclusivo bloqueia compartilhado e exclusivo, compartilhados coexistem, `unlock` repetido, fechar libera). Controle negativo (rodado, revertido): sem `LOCKFILE_EXCLUSIVE_LOCK` o exclusivo vira compartilhado e o teste falha. Sem execução em Linux.
- **Rev 59 (2026-12-04, implementada; verificada no Windows):** §2.44. `Metadata.accessed_ns` (o tempo de acesso, uma dica: `relatime`/`noatime`/atraso do NTFS) e `Dir.set_times(path, FileTimes { accessed_ns, modified_ns })`, em que `none` deixa o tempo como está; link é `EscapesRoot` (Windows abre sem seguir; POSIX confere com `fstatat` e muda com `utimensat(AT_SYMLINK_NOFOLLOW)`). Windows guarda 100 ns. Runtime `tn_os_set_times`; a palavra reservada do `stat` estendido agora traz o tempo de acesso. Teste `crates/driver/tests/os_fs_times.rs` (inclui tempo antes de 1970 e diretório); controle negativo (executado, revertido): ignorar a máscara no Windows zera o tempo de acesso. Não rodado no Linux.
- **Rev 58 (2026-12-04, implementada; verificada no Windows):** §2.43. `Dir.replace` (rename atômico que substitui o destino; diretório em qualquer lado é `IsADirectory`), `Dir.sync` (`fsync` do diretório no POSIX; `Ok` no Windows), `Dir.create_temp` (criação exclusiva com 16 dígitos hexadecimais, até 64 tentativas; a segurança vem da exclusividade, não do nome) com `TempFile`, e `Dir.write_file_atomic` (temporário ao lado, `sync_all`, `replace`, sync do diretório; o temporário é removido em qualquer falha antes da troca). Runtime: `tn_os_rename_replace`, `tn_os_sync_dir`, `tn_os_temp_seed`. Teste `crates/driver/tests/os_fs_atomic.rs`; controle negativo (executado, revertido): sem remover o temporário quando a troca falha, sobra `.sub.tmp-…`. Não rodado no Linux.
- **Rev 57 (2026-12-04, implementada; verificada no Windows):** §2.42. `Dir.create_dir_all` (idempotente; arquivo no fim é `AlreadyExists`, antes é `NotADirectory`, link é `EscapesRoot`), `Dir.remove_all` (link removido sem seguir; cada nível aberto pelo handle verificado do anterior, então um diretório trocado por link vira `EscapesRoot`; `""`, `.` e `..` são `InvalidPath` antes de remover algo) e `Dir.copy_file` (sobrescreve, copia permissões, seguro sobre si mesmo porque abre sem truncar e corta no fim). Só biblioteca. Teste `crates/driver/tests/os_fs_tree.rs`; controle negativo (executado, revertido): tratar link como diretório em `remove_all` dá `EscapesRoot` e deixa a árvore. Não rodado no Linux.
- **Rev 56 (2026-12-04, implementada; verificada no Windows):** §2.41, decisão do dono. `File.flush` vira `Ok` sem efeito (um `File` não tem buffer em espaço de usuário, como pipe e TCP) e a durabilidade passa a `File.sync_all` (`FlushFileBuffers`/`fsync`) e `File.sync_data` (`fdatasync` no Linux; `sync_all` no Windows). Num arquivo aberto sem intenção de escrita os dois devolvem `Ok` sem chamar o sistema, porque o Windows recusaria com `PermissionDenied` e o Linux aceitaria. O §2.39 item 4 passa a citar `sync_all`/`sync_data`. Teste: `crates/driver/tests/os_fs.rs` (flush, sync_data e sync_all num arquivo de escrita e num só-leitura). Controle negativo (executado, revertido): sem a guarda de só-leitura o Windows devolve o braço 4 (`PermissionDenied`). O ramo POSIX (`fdatasync`) compila no `posix_backend`, mas não foi executado no Linux nesta revisão. Fora: sync de diretório e escrita atômica.
- **Rev 54 (2026-12-03, implementada; verificada no Windows e no Linux/WSL2):** §2.39. `write_file` fecha o arquivo em todo caso e reporta o erro do fechamento após uma escrita bem-sucedida (`Write(Source(e))`); se escrita e fechamento falham, vale o erro da escrita. `Watcher.close` devolve `Result<void, OsError>`, libera tudo mesmo após falha e reporta o primeiro erro real do teardown (o cancelamento da leitura pendente é esperado). Um `close` consome o handle; um `close` bem-sucedido não promete durabilidade. FE-Q4, FE-Q3, FE-Q7 e FE-7 registradas como decididas. Teste `crates/driver/tests/os_close_errors.rs` com o runtime de injeção de falhas (`TN_TEST_OS_FAULTS=1`, variante `TN_OS_FAULTS`, separada no cache).
- **Rev 53 (2026-12-02, implementada; verificada no Windows e no Linux):** §2.38. `std.path.AsPath` (`as_path(read self): read PathSlice`), implementado por `string`, `Path` e `PathSlice`; todo parâmetro de caminho público de `std.fs` vira genérico `<P: paths.AsPath>`, então `dir.open("a.txt", Mode.Read)` dispensa a conversão. Fora: `Path.join`, `std.process`, `std.env`; `String`/`StringSlice` não implementam. Linux (WSL2): `tn test tests` 2403/0; `os_dir`, `os_fs`, `os_links`, `os_walk`, `os_watch` e `os_confinement` com o `tn` Linux passam; único vermelho é o `runtime-c` `net_dns` (`CacheCheckFailed`), já registrado.
- **Rev 52 (2026-12-02, implementada; verificada no Windows e no Linux):** Linux (WSL2, ext4, `linux-probe.ps1 -Confinement -Zig`, 2026-12-02): corpus 2400/0, testes de driver de fs incluindo `os_dir` e `os_fs` (portados em `da4d8222`) passam. §2.37. `Dir.open(path, Mode)` com `Mode { Read, Write {writes, existing, absent}, Update {...} }` substitui `OpenOptions`; aberturas só de leitura que criavam o arquivo removidas (FE-Q8); `create`, `remove_file`/`remove_dir` (agora `remove(path, Removal)`), `metadata_no_follow` (`metadata` reporta o link final), `read_dir_entries` (`read_dir` devolve entradas), `read_to_string`/`write_string` removidos; `watch` virou método de `Dir`. Fora: `Watcher.close` falível, esconder helpers internos, `AsPath`, `FileError` plano.
- **Rev 51 (2026-12-01, implementada; verificada em Windows e Linux):** §2.36. `Dir.watch(path, WatchOptions)` devolve um `Watcher` (`next`, `next_until`, `next_cancellable`) de `WatchEvent` (`Created`, `Removed`, `Modified`, `Renamed` pareado, `Overflow`) com `WatchError` (`InvalidState` depois que o diretório observado some). Windows: o diretório é reaberto de forma assíncrona a partir do pai verificado (`ReOpenFile` e nome vazio falham no spike), recursivo nativo, junction não vaza. Linux: `inotify` via `/proc/self/fd/N`, um watch por diretório aberto com `O_NOFOLLOW`, scan após criar (corrida create-then-watch), o pai observado porque com o fd aberto a remoção não gera evento (medido; o primeiro teste no Linux falhou por isso). Testes: `runtime-c/tests/os_watch.rs` e `driver/tests/os_watch.rs`. Controle negativo: com `recursive` ignorado no Windows o teste de runtime falha (`subtree=0`). Fora: macOS; o caminho precisa nomear um subdiretório (não o próprio `Dir`); renomear um diretório dentro de uma árvore recursiva no Linux reconstrói os watches e reporta `Overflow`.
- **Rev 50 (2026-12-01, implementada; verificada em Windows e Linux):** §2.35. `ProcessContext.signals` (`SignalAuthority`), `watch(SignalSet)` devolve um `SignalWatcher` (`wait`, `wait_until`, `wait_cancellable`, `SignalError`), cada watcher vê cada sinal dos seus tipos, a disposição anterior volta no último `close` (em POSIX não é substituída sem `take_over`), `cancel_on` e `ChildProcess.send_signal` (POSIX; `Unsupported` no Windows). Testes: `runtime-c/tests/os_signal.rs` (o driver roda a si mesmo como filho; no Windows num grupo próprio e manda `CTRL_BREAK_EVENT` a si mesmo) e `driver/tests/os_signal.rs` (programa TN; o teste envia o sinal). Controle negativo: com o fan-out entregando só ao primeiro watcher o teste de runtime falha (`b_got=-100`). Fora: `Interrupt` no Windows não foi exercitado (um grupo novo ignora `CTRL_C_EVENT`), e os eventos de fechar/logoff/shutdown não dão tempo garantido.
- **Rev 49 (2026-11-30, implementada; verificada em Windows e Linux):** §2.34. `ProcessAuthority.pipe()` devolve um `PipePair` (carrier; a tupla espera o unpack consumidor) com `PipeReader`/`PipeWriter`, formas com prazo e token (`PipeError`) e `Command.spawn_piped` com as pontas movidas. Spike no Windows: uma ponta overlapped não pode ser reaberta de forma síncrona e o filho precisa de um handle síncrono, então as pontas são síncronas e as chamadas com prazo fazem polling (~1 ms medido).
- **Rev 48 (2026-11-30, implementada; verificada em Windows e Linux):** §2.33. `Dir.walk`/`Walker` sobre `read_dir_entries`: profundidade primeiro, ordenado por bytes do nome, links e outros tipos entregues e nunca descidos, `max_depth`, `directories`, `Stop`/`Skip`, `skip_directory`, `WalkError` com caminho; nenhum enum fechado muda. `Dir.try_clone` é uma reabertura com enumeração própria (uma função de runtime, `tn_os_reopen`, não `dup`); confinamento por autoridade dos handles sob mutação, sem foto da árvore; caminho de erro relativo, vazio = raiz; primeira listagem no primeiro `next`.
- **Rev 47 (2026-11-29, contrato adotado; implementação posteriormente validada em Windows e Linux):** §2.32 adota [`net-tls-specification.md`](../plans/net-tls-specification.md) rev1, com trust store explícito, SNI/ALPN e timestamp da aplicação. Os spikes iniciais eram apenas de viabilidade; a integração cliente/servidor foi entregue, incluindo GC/sem GC. Evidência e resultados posteriores: [entrega TLS](net-tls-implementation.md) e [gate com provider preparado](net-prepared-provider-gate.md).
- **Rev 46 (2026-11-29, implementada; verificada em Windows e Linux; a criação de symlink só em Linux, o host Windows não tem o privilégio):** §2.31. `EntryKind.LinkEntry`, `read_dir_entries`, `metadata_no_follow`, `Permissions` com leitura (`Metadata.mode`, `Metadata.permissions()`) e `set_permissions` por handle verificada, `symlink`/`read_link` (criar e ler, nunca seguir) e `OsError.BrokenPipe`; seis arquivos a migrar. Medido: Linux 6.18 (`fchmodat2` e `/proc/self/fd/N`) e Windows (atributo somente leitura por handle; erro 1314 ao criar symlink; tag `0xA0000003` de junction na listagem estendida).
- **Rev 45 (2026-11-29, implementada):** Transport e restrições numéricas monotônicas, incluindo envio UDP retido e checks finais de endereço. Windows/Linux e GC/no-GC verificados; gate integral 2656/2660 durante edições concorrentes, quatro falhas resolvidas nas reexecuções, sem alegação de um novo gate integral limpo. [Entrega e evidência](net-transport-authority-delivery.md).
- **Rev 44 (2026-11-29, reconciliação documental):** §2.25 item 3 corrige a promessa de variantes com prazo/token para `listen`. Somente `connect` as oferece; a espera por conexão fica em `accept`. Sem alteração de implementação ou nova alegação de gates. `Transport`, atenuação e TLS eram propostas naquele checkpoint; foram posteriormente entregues nas revisões45 e47, com evidências nos registros acima.
- **Rev 40–43 (2026-11-29, implementadas):** §2.26–2.28: UDP/opções, `TcpSplit` com extração única das metades e fechamento gracioso, DNS com quatro workers/dezesseis consultas na fila e espera por evento/token. Validação nativa e pública Windows/Linux concluída, incluindo GC/no-GC, herança atômica, EINTR e fronteira trusted dos helpers. Gate completo 2.645/2.645 (um benchmark manual ignorado), corpus 2.358/0 e ledger sem drift/regressão: [`net-n3-n5-delivery.md`](net-n3-n5-delivery.md).
- **Rev 36 (2026-11-29, implementada):** §2.22, prazos. `std.time.Deadline` (ponto monotônico sobre `Instant`), `ChildProcess.wait_until` (`WaitError`; no timeout o filho continua vivo e devido) e `Command.output_until` (`ProcessError.TimedOut`). Token de cancelamento, `run` com prazo e relógio de parede seguem adiados.
- **Rev 39 (2026-11-29, implementada):** §2.25. `std.net` TCP: `SocketAddr`, `NetError`, `NetAuthority` (`ProcessContext.net`), `TcpListener`, `TcpStream` com prazo e token; o fragmento de runtime liga quando um fonte do programa nomeia `std.net` ou `.net` (símbolos fracos no runtime cobrem os demais).
- **Rev 38 (2026-11-29, implementada para `std.net` na rev 39):** §2.24. Fragmento de runtime: C embutido, compilado para um objeto próprio em cache e ligado com as bibliotecas de sistema do módulo. A rev 39 refinou o gatilho: fontes fora da stdlib nomeiam `std.net` ou `.net`; carregar `std.context` sozinho não exige o fragmento.
- **Validação TCP (2026-11-29, sem nova regra normativa):** casos de evento residual sem dados, cancelamento com socket pronto, prazo expirado e EINTR; limites de latência verificados em p99, com resultados e limitações em [`net-validation-follow-up.md`](net-validation-follow-up.md). DNS com pool limitado e `split` concorrente foram entregues nas rev40–43; veja a entrega N3–N5 acima.
- **Falhas de recursos TCP (2026-11-29, sem nova regra normativa):** `InitOnceExecuteOnce` publica a inicialização Winsock concluída e permite nova tentativa após erro; setup tem rollback verificado, preservando o erro original; `TcpStream.close` propaga o erro e consome o handle mesmo na falha, enquanto drop o ignora. Injeção de falhas e integração GC/no-GC em Windows/Linux: [`net-p2-follow-up.md`](net-p2-follow-up.md).
- **Rev 37 (2026-11-29, implementada):** §2.23. `core.cancellation.CancelToken` (polled e `signaled`), `Deadline.never`, `ChildProcess.wait_cancellable` e `Command.output_cancellable` (`WaitError.Cancelled`, `ProcessError.Cancelled`).
- **Rev 35 (2026-11-25, implementada):** §2.21 item 2. A base de recursos de um escopo, sem `TN_PACKAGE_ROOT`, é o diretório do executável em execução (Phase 44 §26 item 6, rev 36).
- **Rev 34 (2026-11-25, implementada):** §2.21, escopos de projeto. `FileSystemAuthority.open_project_root()` e `open_scope(name)` abrem um escopo declarado no `build.tn` (Phase 44 §26) como `Dir` confinado (a mesma regra de `open_root`; Windows e Linux). Um nome literal que o alvo não declara é E4441 na chamada; um nome não literal desconhecido, ou sem base de recursos, é `NotFound`. O escopo nomeia um diretório e não dá autoridade. Fecha o OS-Q1. Implementado em `std.fs` (leitura da tabela emitida e de `TN_PACKAGE_ROOT` via `std.env`); testes em `driver/tests/scope_path.rs`.
- **Rev 33 (2026-11-25, implementada):** §2.20, terminação cooperativa. `ChildProcess.request_stop()` e `RunningChild.request_stop()` pedem ao filho que termine e voltam na hora, sem consumir o filho: `SIGTERM` no POSIX (ao grupo inteiro sob `ManagedGroup`), `Unsupported` no Windows (um evento de console só alcança o filho com console e grupo próprios, o que mudaria o `Ctrl-C` de todo filho). Quem chama espera e escala para `force_stop`. Novo `tn_os_child_request_stop` no runtime. Testado: `driver/tests/os_process.rs` (Linux: o filho trata `SIGTERM` e sai com 42; Windows: `Unsupported` e `force_stop`). **Controle negativo (Linux):** sem enviar o sinal o filho sai com 0. Resta: `open_project_root` (OS-Q1); macOS fora de escopo.
- **Rev 32 (2026-11-25, implementada):** §2.19, `Stdio` de arquivo. `Command.stdin_file`, `stdout_file` e `stderr_file` (consumindo um `File`) ligam o fluxo do filho a um arquivo aberto; `Stdio` não mudou. O comando guarda o `File`; o filho recebe uma duplicata própria do handle (herdável no Windows, `dup` no POSIX), então o `File` do pai segue válido e o offset do SO é compartilhado. `output()` ignora os arquivos. O runtime ganhou três parâmetros (`file_in`, `file_out`, `file_err`; -1 = nenhum) em `tn_os_process_spawn`. Testado: `runtime-c/tests/os_process.rs` e `driver/tests/os_process.rs` (Windows e Linux). **Controle negativo:** com a biblioteca ignorando os arquivos, o teste vê 0 bytes no arquivo de saída em vez de 8. Resta: terminação cooperativa; macOS fora de escopo.
- **Rev 31 (2026-11-25, implementada):** §2.18, o ambiente exato. `EnvironmentView.args_os()` (`Array<Path>`), `var_os(PathSlice): Path?`, `vars_os()` (`OsVar { name, value }`) e `current_dir_os(): Path?`, na forma que o sistema guarda: bytes crus em POSIX, WTF-8 no Windows (a linha de comando UTF-16 com substitutos soltos preservados). O runtime captura a forma exata na partida, ao lado da com perda (`tn_process_arg_raw_*`, `tn_env_{name,value}_raw_*`, `tn_env_find_raw`, `tn_cwd_fetch_raw`); a API com perda não mudou. Fecha o adiamento do §2.13 item 6 (rev 23). Testado: `runtime-c/tests/process_env.rs` (argumento `a\xffb` e variável `v\xfe` em POSIX; substitutos soltos U+D800/U+DC00 no Windows, mais a busca exata e a regra de maiúsculas de cada alvo) e `driver/tests/os_env_exact.rs` (um programa TypedNative que imprime os bytes). **Controle negativo:** com o acessor exato devolvendo a forma com perda, o argumento vira `239,191,189` (U+FFFD) e o teste falha. Windows e Linux.
- **Rev 30 (2026-11-24, implementada):** §2.17 item 9, `ManagedGroup` (decisão do dono, 2026-11-24). `ProcessLifetimePolicy` (`IsolatedChild`, `ManagedGroup`) e `Command.lifetime`. Windows: Job Object anônimo com `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, o filho é criado suspenso, atribuído ao job e só então retomado, para que não crie um descendente fora dele; POSIX: grupo de processos próprio (`setpgid` no filho e no pai, cobrindo a corrida). `force_stop`, `RunningChild.stop()` e a terminação por limite do `output()` encerram o grupo todo; `wait`/`run`/`output()` derrubam o grupo depois de recolher o filho direto; com `ManagedGroup`, `output()` também encerra o grupo quando o filho direto termina e um descendente ainda segura um stream capturado (um vigia no Windows, `waitid` com `poll` em POSIX), então não trava; `detach` solta o filho e o grupo e os deixa rodando. Testado com um filho que deixa um neto vivo (`tree`, `tree-sleep`, `tree-pipe`): isolado deixa o neto, gerenciado o encerra, a coleta não trava, `detach` mantém o grupo. **Controles negativos:** sem o Job Object (Windows) e sem o `kill` do grupo no `wait` (Linux) o teste do runtime falha. Não é um sandbox: um descendente que cria sessão ou grupo novo (POSIX), ou um processo que o job deixe sair, escapa; em POSIX o grupo é endereçado pelo pid do filho direto. Continuam fora: `Stdio` de arquivo, terminação cooperativa e macOS.
- **Rev 29 (2026-11-24, implementada):** §2.17 item 8 e o restante do I7 que a OS-D15 não adiou. `Command.run(authority, body)`: spawna com os streams configurados, chama `body` com um `RunningChild` (visão emprestada: `id`, `stdin()`, `stdout()`, `stderr()`, `close_stdin()`, `stop()`) e, quando o corpo volta, fecha a entrada do filho, espera e recolhe; o filho não pode vazar e não há obrigação de término para o chamador. `Stdio.Close` (o filho não recebe handle: POSIX fecha o descritor no filho, Windows não passa handle padrão; com os três fechados a lista de handles herdáveis leva um dispositivo nulo sobressalente). `Command.env_remove(name)` (marcador `0xFFFFFFFF` no tamanho do valor; `env` e `env_remove` valem na ordem da chamada). Runtime novo: `tn_os_child_terminate`. Testado com um filho que informa se o descritor 0 existe (`closed`/`open`), o que distingue `Close` de `Discard`; controle negativo: tratando `Close` como `Discard` o teste falha. Windows e Linux. Continuam fora: `ManagedGroup` (adiado pela OS-D15), `Stdio` de arquivo (a forma da API é detalhe em aberto do Design 13.2), terminação cooperativa e macOS.
- **Rev 28 (2026-11-24, implementada):** §2.17, o núcleo de processos (I7). `Command` (`new`, `from_path`, `arg`, `arg_path`, `cwd`, `env`, `env_clear`, `stdin`/`stdout`/`stderr`), `Stdio` (`Inherit`, `Pipe`, `Discard`), `ChildProcess` com `wait`, `force_stop` e `detach` (cada um consome o filho), `ExitStatus` (`success`, `code`, `signal`) e `Command.output()`, que drena stdout e stderr **concorrentemente** em buffers limitados por `ByteLimit` e devolve `ProcessError.OutputLimitExceeded` com o que foi capturado quando um limite estoura (o filho é parado e recolhido). Soltar um `ChildProcess` sem `wait`/`force_stop`/`detach` termina o processo com `typednative: child process dropped without wait or detach` (OS-Q6 decidida: verificação em tempo de execução na v1). Windows: `CreateProcessW` com lista explícita de handles herdáveis, `output()` com uma thread auxiliar; POSIX: `fork`/`execve` com `poll`, o erro de `exec` volta por um pipe. Testado: `runtime-c/tests/os_process.rs` (Windows e Linux), `driver/tests/os_process.rs` (ponta a ponta, Windows e Linux) e `posix_backend.rs` (o ramo POSIX compila com `-Werror`). Fora: `run` (a forma estruturada com closure), `ManagedGroup`, `Close` e `Stdio` de arquivo, `env_remove`, terminação cooperativa, macOS; um filho desanexado fica zumbi em POSIX até este processo terminar; `force_stop` não alcança os descendentes (`IsolatedChild`), e um descendente que herdou um pipe pode segurar a coleta do `output()`.
- **Rev 27 (2026-11-24, implementada):** §2.14 item 6, o confinamento em Linux. `open_root` passa a funcionar em `linux` além de `windows` (macOS e os demais alvos continuam `Unsupported`). A suíte I5 (`crates/driver/tests/os_confinement.rs`) agora roda com regras POSIX (drive, `\` e stream alternativo são nomes comuns inexistentes; links são symlinks) e **passou em Linux** (WSL2, glibc, ext4, `tn` cruzado com zig); com o `O_NOFOLLOW` removido do runtime ela **falhou** (controle negativo), e voltou a passar ao restaurá-lo. Três defeitos do runtime POSIX achados nessa execução foram corrigidos (symlink aberto como diretório vira `EscapesRoot`, a listagem repetida do mesmo handle volta a ver as entradas com `rewinddir`, listar um handle que não é diretório é `NotADirectory` também no Windows). Limites: só Windows (NTFS) e Linux (glibc, ext4); um componente trocado *dentro* de uma chamada não é exercitado; macOS, outros sistemas de arquivos e outros kernels não foram cobertos.
- **Rev 26 (2026-11-24, implementada):** §2.16, as operações de diretório e os helpers de uma chamada (I4). `Dir` ganha `create_dir`, `remove_file`, `remove_dir`, `rename` (sem substituir o destino), `metadata` (`Metadata`/`EntryKind`) e `read_dir` (só nomes, sem `.`/`..`, ordem não especificada), todas sobre o percurso de §2.14 (`..` não sai da raiz, link é `EscapesRoot`); e os helpers `read_file`/`read_to_string` (com `ByteLimit` e `ReadFileError`/`ReadTextFileError`, que mantêm exaustão do limite, falha de alocação e falha de E/S em arms distintos — fecha P51-11-R1) e `write_file`/`write_string` (cria ou trunca, escreve tudo, fecha). Runtime: `tn_os_create_dir`, `tn_os_remove_file`, `tn_os_remove_dir`, `tn_os_rename`, `tn_os_stat_at` e `tn_os_list_dir` (nomes em WTF-8), com os ramos Windows e POSIX (o POSIX é compilado por `posix_backend.rs`, não executado). Testes: `crates/runtime-c/tests/os_files.rs` e `crates/driver/tests/os_dir.rs`. Ficam I5 (conformidade), I6 (POSIX) e I7 (processo).
- **I6 (2026-11-24, concluído para Linux pela rev 27; abaixo o registro da etapa da camada C):** `scripts/linux-probe.ps1` compila no Windows (zig) e executa, numa distro WSL2 mínima (kernel Linux real, ext4), o `tn` e os testes `os_files` e `process_env` do `runtime-c`: `os_files` 1 e `process_env` 4 passam, e `tn test tests` dá 2290 passed (verificação de tipos). A execução achou e corrigiu três defeitos do runtime: um symlink aberto como diretório respondia `NotADirectory` em vez de `EscapesRoot` (no Linux `O_NOFOLLOW|O_DIRECTORY` dá `ENOTDIR`), a listagem repetida do mesmo handle vinha vazia (`dup` partilha o deslocamento; falta `rewinddir`) e listar um handle que não é diretório era `Other` no Windows e `NotADirectory` em POSIX (agora `NotADirectory` nos dois). **Não** é a suíte I5 em POSIX: o `std.fs` ponta a ponta continua `Unsupported` fora do Windows (OS-D11), os casos adversariais de concorrência não correram, o compilador C usado foi o `clang` do zig e só WSL2 em ext4 foi exercitado; nenhuma alegação de confinamento seguro em POSIX. Histórico, bloqueado antes desta execução: não há host Linux nesta máquina (`wsl.exe` sem distribuição instalada; sem Docker/Podman), portanto o ramo POSIX não pode ser executado e `open_root` continua `Unsupported` fora do Windows. Preparação: o `open` POSIX passa a recusar um diretório aberto como ficheiro (`IsADirectory`, como o Windows e §2.14 item 5) e o ramo é compilado por `posix_backend.rs` em cada execução; a suíte de confinamento equivalente corre quando houver um host Linux (o gate só vira depois).
- **I5 (2026-11-24, testes):** a suíte de conformidade de confinamento (`crates/driver/tests/os_confinement.rs`, Design 17.3) passa no Windows: junções na raiz e em profundidade recusadas por todas as operações; `..` em todas as profundidades; caminhos absolutos, de drive, com `\`, com stream alternativo e nomes de dispositivo; uma raiz aberta por junção; e o teste sincronizado que substitui um diretório por uma junção entre operações e renomeia um ficheiro aberto (os handles mantêm os objetos verificados). Com isto a linha do Windows pode dizer **secure**; o ramo POSIX continua apenas compilado (I6). Limites registados: v1 recusa todos os reparse points internos à raiz (a suíte fixa a recusa, não um link interno aceite); a substituição de um componente *dentro* de uma chamada não é interposta; o teste estático precisa de um host que crie junções e só exercita symlinks quando o developer mode o permite.
- **Rev 25 (2026-11-24, implementada):** §2.15, parâmetros de teste nativo (I3c). Um `@test` pode receber `std.context.ProcessContext` e/ou `std.testing.TestEnv`, cada um no máximo uma vez. `TestEnv` expõe `scratch: Dir` sobre `TN_NATIVE_TEST_DIR` e `package: Dir` sobre `TN_TEST_PACKAGE_ROOT`, abertos via `FileSystemAuthority.open_root` (gate Windows e arms de `OsError`); `TestEnv.new(context)` devolve `Result<TestEnv, OsError>` (`NotFound` sem a variável). O dispatcher gerado constrói e passa os valores; a construção é trusted. Testes em `crates/driver/tests/native_tests.rs`. Ficam I6 (POSIX) e I7 (processo).

- **Relogio implementado (2026-11-20):** `std.time` (`Instant`, `Duration`, `Instant.now`) sobre `tn_clock_monotonic_ns` (QPC / `CLOCK_MONOTONIC`, aborta em falha); `bench` implementado (`std.time.bench`, assinatura de 4 argumentos).
- **Rev 24 (2026-11-22, implementado):** §2.14, os recursos de arquivo: `open_root`, `Dir` (`open_dir`, `open`, `open_read`, `create`, `close`) e `File` (os cinco protocolos de E/S sobre `OsError`, `len`, `set_len`, cursor do arquivo), o caminho percorrido componente a componente com `..` que nao sai da raiz (`EscapesRoot`), links nunca seguidos, `InvalidMode` para escrita posicional em arquivo de append. So Windows (OS-D11). Quarta fatia do provedor de SO.
- **Rev 23 (2026-11-22, implementado):** §2.13, caminhos: `std.path` com `Path`/`PathSlice` (bytes crus em POSIX, WTF-8 no Windows), `to_text` verificado, `to_text_lossy`, `join` e conversoes explicitas pelos codecs de `core.encoding` (`path_from_encoded`, `path_encode`, com os argumentos de tipo explicitos como `decode_into`). `args_os`/`var_os` ficam adiados com a captura exata dos argumentos. Terceira fatia do provedor de SO, segunda metade.
- **Rev 22 (2026-11-22, implementado):** §2.12, o dominio de erro: `FsError` passa a `OsError` (compartilhado por arquivos, streams, pipes e filhos) com os 13 arms fechados do OS-D8; nada emite ainda os arms do provedor (a I3b). Terceira fatia do provedor de SO, primeira metade.
- **I2 (2026-11-22, implementado no runtime, sem revisao de spec):** a camada `tn_os_*` de arquivos (`open_host_dir`, `open`, `read_at`, `write_at`, `close`, `stat`, `set_len`, `sync`) com a convencao OS-D3 (`>= 0` resultado, `< 0` e `-(tipo)`; codigo bruto em `tn_os_last_code`), abertura relativa a handle por componente (Windows: `NtCreateFile` com `RootDirectory`; POSIX: `openat` + `O_NOFOLLOW`), todo reparse point recusado como `EscapesRoot`, offset explicito (`UINT64_MAX` = anexar). Medido (OS-Q7): num handle so de append, um offset explicito anexa. Testes `crates/runtime-c/tests/os_files.rs` (executado no Windows) e o ramo POSIX compilado por `posix_backend.rs`. A biblioteca (`File`, `FsRoot`, `FsError` ampliado) e a I3.
- **Rev 21 (2026-11-21, implementado):** §2.11, os streams padrao: `ProcessContext.stdio` (`StdioAuthority`) com `Stdin` (`Reader`), `Stdout`/`Stderr` (`Writer` + `Flush`), dominio de erro `FsError` com o novo braco `Other(i32)`; a leitura bloqueante nao trava a coleta (`TN_GC_BLOCKING`). Segunda fatia do provedor de SO (I1b).
- **Rev 20 (2026-11-21, implementado):** §2.10, `EnvironmentView` (`args`, `var`, `vars`, `current_dir`) sobre uma captura no inicio do processo feita pelo `main` gerado (`argc`/`argv`); decodificacao UTF-8 com perda. Primeira fatia do incremento do provedor de SO (`docs/design/phase51-os-provider-design.md`, I1).
- **Rev 19 (2026-11-20, especificada):** §2.9 especifica o relogio monotonico de `std.time` (`Instant`, `Duration`, `bench`); aberto OPEN-51-T1 (assinatura de `bench`); nada implementado.

- Entregue: superfície `std.context.ProcessContext` + 3 handles e regra de entrada E5101 (51A); `FsError`/`OpenOptions` com validação portátil (51B-R2); codecs base64/hex/utf16_le, `decode_all`/`encode_all` e fronteira de despacho 51C-R6 (E2506).
- Pendente (revisto em 2026-12-03): regras de lifetime/efeitos/imports sem superfície; outros alvos POSIX além de Linux e a forma em tupla de `pipe()`. A rev 87 entregou `run_piped`. Decididos em 2026-12-04 (dono): links dentro da raiz continuam recusados (`EscapesRoot`) como regra final do v1 (OS-D10); atributos estendidos e ACLs ficam fora do v1 (não-objetivos do §1, Design §14.5). Entregues desde a linha anterior: `std.os.unix` (modo de criação, rev 63, OPEN-FSX-Q2), `set_times` (rev 59), travas de arquivo (rev 60), hard links (rev 61), o processo (51D, revs 28-33), o lint de contexto (`tn lint context`, rev 18), a ergonomia do fs (revs 52-54) e a lacuna `BOUND-INT-LITERAL-UNCHECKED` (2026-12-03). O confinamento Windows e Linux está implementado e passou a suíte I5 (2026-11-24).
- **Adiado (decisão do dono, 2026-12-04): tudo que é específico de macOS.** Inclui `open_root`/confinamento, `watch`, `request_stop`/sinais, `ManagedGroup` e a execução das suítes de conformidade em macOS. A spec já manda responder `OsError.Unsupported` nesse alvo (§2.14 itens 1 e 6, §2.17, §2.36 item 6); nada muda nela. Motivo: não há host macOS para verificar, e a regra do Design 17.3 proíbe declarar confinamento seguro sem executar a suíte no alvo. Reabre quando houver um host macOS disponível para a suíte I5.
- Desvio principal: §2.5 "application code MUST NOT bless memory" **passou a ser imposto (rev 15, 2026-10-17, RC-14, D8):** `IoWriteRegion.commit`/`as_raw_parts` e `IoBufferMut.spare_capacity` levam `@trusted_access` (na declaração da interface **e** na implementação), então `commit` fora de `trusted` é **E4009** — inclusive a chamada resolvida pela interface; antes era aceito (A51-01).
- Decisão do usuário: ESPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.

**Contestação do banner (auditoria):** a afirmação de rev 13 "the specified set is landed" é parcial: a regra §2.5 (aplicação não pode abençoar memória) é do ready-set e não está imposta. A classe do banner (Partial) foi mantida; a spec não foi corrigida. O parágrafo "Phase 51 ready-set audit" (§8) repete a afirmação e foi movido para a seção 7 sem correção.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-14 | Encapsulamento da stdlib e fronteira `trusted` | A51-01 |
| — | sem causa-raiz atribuida | A51-02, A51-03, A51-06, A51-08, A51-07, A51-04, A51-05 |

<!-- rc:end -->

- Veredictos: DEFERRED 10, DEVIATES 1, MISSING 2, OK 16, PARTIAL 3, UNTESTED 5, UNVERIFIED 1 (total 38 regras).
- Banner (verificação, §3 da auditoria):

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

- Observação (auditoria §4): o ID `P51-09` tem dois significados (Plan: spelling de `scope_path` em project JSON/build; spec: spelling `file.decode(.base64)`). Não corrigido (A51-03).
- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A51-01** (alta, impl-defect) — Chamada a `trusted function` (`IoWriteRegion.commit`, `IoByteBuffer.spare_capacity`) aceita em código não-trusted; `commit(n)` sem escrita expõe bytes não inicializados em `bytes()` — regras: P51.2.5.u2, §5 linha 3; dono: ty (E4001 estendido a chamadas de `trusted`) / alloc.io
  - **A51-02** (média, impl-defect) — **corrigido (rev 16, 2026-10-23):** os handles `FileSystemAuthority/ProcessAuthority/EnvironmentView/ProcessContext` levam `@trusted_access`; construí-los fora do módulo definidor e de `trusted` é **E4009** (fixtures `tests/layers/process_*fabricated*.tn`). Antes: fabricáveis por qualquer importador — regras: P51.2.1.u8; dono: stdlib std.* / Fase 51 I2
  - **A51-03** (média, spec-defect) — ID `P51-09` com dois significados (Plan × spec) — regras: §6; dono: docs/plans fase 51
  - **A51-04** (baixa, test-missing) — E5101 testado só na forma `i32`; 2 params e tipo homônimo sem teste — regras: P51.2.1.u1; dono: driver tests
  - **A51-05** (baixa, test-missing) — Dispatch dinâmico de `Writer/ReadAt/WriteAt/Flush` sem teste — regras: P51.2.8.u1; dono: tests/layers
  - **A51-06** (baixa, UNVERIFIED) — `Codec`/`decode_all` nome vs. semântica (uma chamada de `decode`) — regras: P51.8.I4.u1; dono: alloc.encoding
  - **A51-07** (baixa, impl-defect) — Lint "contexto não é parâmetro de lib" ausente — regras: P51.2.1.u4; dono: lint
  - **A51-08** (baixa, design-open) — `FsError.InvalidMode` declarado sem emissor — regras: §4; dono: Fase 51 51B

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P51.2.1.u1 | OK | `driver/src/pipeline.rs` bloco `if building`; teste `codegen.rs:entry_signature_is_validated` — Teste cobre só `main(x: i32)`. Probe (tn build): 2 params e tipo de usuário homônimo `ProcessContext` também dão E5101 — sem teste | codegen.rs:entry_signature_is_validated |
| P51.2.1.u2 | OK | `building` guard; `tests/layers/process_context.tn` (`//@ check-only`) | tests/layers/process_context.tn |
| P51.2.1.u3 | OK | `codegen-c/src/runtime.rs:130`; `process_context_differential` ("7") | — |
| P51.2.1.u4 | MISSING | nenhum lint em `rg` (crates) — Baixa; spec diz "lint, não proibição de tipo". Sem diagnóstico | — |
| P51.2.1.u5 | UNTESTED | probe: `std.io.IoProvider.current()` → E0201 (símbolo não existe); sem teste — Verdade por ausência de superfície | — |
| P51.2.1.u6 | DEFERRED | sem provider (§8 I2) — Spec registra | — |
| P51.2.1.u7 | MISSING | `rg scope_path crates` = 0; nenhum teste — Spec/Plan (P51-09 do Plan) OPEN; superfície inexistente → nada aceito silenciosamente | — |
| P51.2.1.u8 | PARTIAL | `STD_FS`: `FileSystemAuthority {}` fabricável (probe p4 check OK: `ProcessContext(fa, ProcessAuthority(), EnvironmentView())`) — Documentado; inerte hoje | — |
| P51.2.2.u1 | DEFERRED | sem provider | — |
| P51.2.2.u2 | DEFERRED | sem recurso OS | — |
| P51.2.3.u1 | DEFERRED | nenhuma operação OS declarada — "no surface yet" (§8) | — |
| P51.2.4.u1 | OK | `CORE_IO` `Reader.read_bytes`; `core_io_completion.tn`, `core_io_reader_writer.tn` — Fase 50 é a dona | core_io_completion.tn, core_io_reader_writer.tn |
| P51.2.4.u2 | OK | `core.io.read_exact` (`n == 0` → `UnexpectedEof`); `core_io_completion.tn` l.149/203 | core_io_completion.tn |
| P51.2.4.u3 | DEFERRED | sem provider | — |
| P51.2.4.u4 | UNTESTED | probe b3: `IoWriteRegion` → `Slice<u8>` = E0301; sem teste negativo em `tests/` | — |
| P51.2.4.u5 | OK | `ALLOC_IO` `ReadToEndError.{LimitExceeded,Alloc,Source}`; `alloc_io_read_to_end.tn` l.70 — Cap não representável (`try_cast<usize>` falha) → `LimitExceeded`: inalcançável em 64-bit, UNTESTED | alloc_io_read_to_end.tn |
| P51.2.5.u1 | OK | `read_buf`/`write_buf` em `ALLOC_IO`; `alloc_io_read_buf.tn`, `alloc_io_buffer.tn` | alloc_io_buffer.tn, alloc_io_read_buf.tn |
| P51.2.5.u2 | DEVIATES | `ALLOC_IO` `IoWriteRegion.commit`/`IoByteBuffer.spare_capacity` são `trusted function` mas chamáveis de código não-trusted; probe `g10c/a1.tn` (check+run): `wr.commit(5)` fora de `trusted` → `b.len()==5`, imprime 5 — **ALTA**. E4001 só protege `raw_*`/`from_address` (check.rs:10744–10988), não chamada a função `trusted` | g10c/a1.tn |
| P51.2.5.u3 | UNTESTED | `IoByteBuffer` sobre `Array<u8>`; sem teste de relocação | — |
| P51.2.6.u1 | DEFERRED | "no surface yet" | — |
| P51.2.7.u1 | OK | `STD_FS` `OpenOptions`; `fs_open_options.tn` — Design §4.4 mostra builder fluente (`.read(true)`...): não implementado (só struct) — não normativo na spec | fs_open_options.tn |
| P51.2.7.u2 | OK | `OpenOptionsMethods.validate`; `fs_open_options.tn` caso 3 (`0011110`) | fs_open_options.tn |
| P51.2.7.u3 | OK | idem; caso 4 | — |
| P51.2.7.u4 | OK | idem; caso 5 | — |
| P51.2.7.u5 | OK | idem; caso 6 — Cláusula `!append` é redundante (append já exige write) | — |
| P51.2.7.u6 | UNTESTED | `validate` existe isolada; não há chamada de abertura — Spec admite ("fixes the rule and not its test") | — |
| P51.2.7.u7 | DEFERRED | sem provider | — |
| P51.2.7.u8 | DEFERRED | sem mecanismo de extensão | — |
| P51.2.8.u1 | PARTIAL | `CORE_IO` interfaces sem genéricos; `io_dispatch_boundary.tn` cobre só `Reader<IoError>.read_bytes`. Probe c1 (`Writer<IoError>` valor, run) → 3 — `Writer/ReadAt/WriteAt/Flush` como valor dinâmico sem teste no repo | io_dispatch_boundary.tn |
| P51.2.8.u2 | OK | `ALLOC_IO` (`read_buf`, `write_buf` funções livres); `alloc_io_read_buf.tn` | alloc_io_read_buf.tn |
| P51.2.8.u3 | OK | `ty/check.rs:2171`; `io_dispatch_generic_refused.tn` (`//~ ERROR E2506`) — Diagnóstico ocorre na *spelling do tipo* `G`, não "na formação do valor" | io_dispatch_generic_refused.tn |
| P51.3.u1 | DEFERRED | sem provider | — |
| P51.5.u1 | UNTESTED | tipos nominais distintos; sem teste dedicado | — |
| P51.5.u2 | DEFERRED | dono Fase 47; sem operação OS | — |
| P51.7.1.u1 | PARTIAL | `Codec` enum (`ALLOC_ENCODING`); `decode_all(.base64, …)`; `encoding_decode_all.tn` — Só one-shot; streaming barrado por E0301 (`codec_streaming_erased_refused.tn`) | encoding_decode_all.tn |
| P51.7.2.u1 | OK | `tests/layers/cast_widen.tn`, `cast_narrow.tn` — Fase 52 | cast_narrow.tn, tests/layers/cast_widen.tn |
| P51.8.I4a.u1 | OK | `alloc_encoding_{base64,hex,utf16_le}.tn` + `.expected` = dígitos do banner (conferido) | — |
| P51.8.I4.u1 | UNVERIFIED | `drive_byte_decoder` chama `d.decode(output)` uma vez (stdlib.rs ~4905) — Nome sugere "tudo", código faz uma chamada; não verifiquei se `Decoder.decode` itera internamente | — |

## 4. Diagnósticos

| Código | Declarado na spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E5101 | §2.1, §5 | `driver/src/pipeline.rs` (~829) | `codegen.rs:entry_signature_is_validated` | OK (1 forma testada de 3) |
| E2506 | §2.8, §5 | `ty/src/check.rs:2171` | `io_dispatch_generic_refused.tn`, `interfaces/not_object_safe*.tn` | OK |
| E0301 | §7.1 (escape de valor erased) | `ty` (E0301 mismatch/escape) | `codec_streaming_erased_refused.tn` | OK (código de uso geral reutilizado) |
| E0306 | §7.1 (`.name` sem expectativa) | Fase 46 | fora do escopo | UNVERIFIED |
| E0002 | §7.1 (`as` não parseia) | parser | — | STALE: rev 7/8 de §7.2 diz "as não parseia"; `try_cast` é o caminho |
| E5004 | (ativação de extensão) | `ty`/resolve | probe b2 (`validate()` sem import de `OpenOptionsMethods`) | Órfão em relação à spec (não citado em Fase 51) |
| E50xx/E51xx (blocked) | "não alocados" (§5 fim) | — | — | DEFERRED; `docs/IMPLEMENTATION_PLAN.md:154` reserva E51xx |

## 5. Mapa de implementação (informativo)

- Biblioteca-fonte `.tn` embutida: `crates/resolve/src/stdlib.rs` — `STD_FS` (`FsError`, `OpenOptions`, `OpenOptionsMethods`, `FileSystemAuthority`), `STD_ENV` (`EnvironmentView`), `STD_PROCESS` (`ProcessAuthority`), `STD_CONTEXT` (`ProcessContext`), `CORE_IO`, `ALLOC_IO` (`IoBuffer`, `IoWriteRegion`, `read_to_end`), `ALLOC_ENCODING` (Base64/Hex/Utf16Le, `Codec`, `decode_all`, `encode_all`).
- E5101: `crates/driver/src/pipeline.rs` (bloco `if building`, usa `resolution.res.process_context` definido em `crates/resolve/src/lower.rs:227`).
- E2506: `crates/ty/src/check.rs:2171`. Entrada com contexto zero-inicializado: `crates/codegen-c/src/runtime.rs:130`, `crates/codegen-llvm/src/runtime.rs:292`.
- Gate de `raw_*` (E4001): `crates/ty/src/check.rs` ~10744-10988 — não cobre chamadas a `trusted function` (A51-01).
- Exemplo verificado: `tests/layers/process_context.tn` → gate E5101 em `pipeline.rs` → `EntryContext` em `codegen-c/runtime.rs:130`.
- Testes: `tests/layers/` (`process_context`, `fs_open_options`, `io_dispatch_boundary`, `io_dispatch_generic_refused`, `codec_streaming_erased_refused`, `core_io_*`, `alloc_io_*`, `alloc_encoding_*`, `encoding_*`); `tests/interfaces/interface_value_{write_local,read_projection,write_projection}.tn`; Rust: `crates/driver/tests/codegen.rs`.

## 6. Incrementos

| Incremento | Estado |
|---|---|
| I1 — conformance trace do ready set | Landed (rev 4) |
| I1b — checagens das regras de autoridade | Não iniciado (sem superfície para violar; bloqueado por P51-08) |
| I2 — superfície 51A | Parcial (rev 2): `ProcessContext` + handles + E5101; falta provider real e semântica de grant/lifetime |
| I3a — 51B opções portáteis | Landed (rev 3) |
| I3 — 51B filesystem | Implementado em Windows e Linux. Confinamento, permissões, walk, watch, links, operações em árvore, substituição atômica, horários, locks e modos de criação (revs 24–26, 46–63 e 89). |
| I4a — inventário de codecs | Parcial (revs 5-7): base64, hex, utf16_le; entradas fluentes one-shot nos revs 10-12 |
| I4 — remanescente 51C | Parcial: streaming barrado por E0301; P51-19 fechado no rev 14 |
| I5 — 51D processo | Implementado em Windows e Linux. Command, ChildProcess, Stdio, grupos, pipes, sinais, captura e pipelines sync/async, encerramento e empréstimos (revs 28–37, 49–50 e 87–90). Otimizações no [backlog](subprocess-backlog.md). |

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** **Partial** — rev 14 writes 51C-R6 (the P51-19 dispatch boundary) and records the neighboring §7.3 materialization gap; rev 12 lands the inventory's write side (`encode_all` symmetric with `decode_all`) and records the extension-receiver gaps; rev 11 lands the inventory's fluent one-shot entry (`decode_all` over `io.Reader<DecodeError>`, the contextual value naming the codec); rev 10 records the codec inventory's default constructors and the selector's two blockers (the domain split and the interface-value escape rule); rev 9 records **P51-09**'s blocker closed by Phase 46 rev 18 (the contextual `.codec` value parses and resolves; the inventory's fluent extensions remain); rev 5 ships the first codec-inventory entry (base64, both directions, via the landed generic constructor path); rev 4 traces the ready set to its covering evidence and records the increment’s limitations (L1–L3, §6); rev 3 lands 51B’s portable-option half (`FsError`, `OpenOptions` and its validation), and rev 2 the 51A bootstrap slice (the `ProcessContext` surface, the entry rule and **E5101**), so the Specification now also fixes the entry contract; it remains drafted for the portions the Plan's readiness verdict names as ready: explicit authority with no ambient provider lookup, resource-bound providers, byte-only short I/O, an explicit `ByteLimit`, owned completion buffers, and no hidden import side effect. The 51A public signatures, 51B confinement, 51D process lifetime, and the cancellation/settlement rules stay **blocked** on the decisions in §6, so **no normative rule is written for them here**. 51C's borrowed/owned byte contract and its owning adapters are already realized as Phase 50 §6.3 plus `alloc.encoding`/`alloc.io` (Phase 50 revs 68, 71–74).
~~~~

### §7.3 — Interface-value materialization from a named local (corpo; origem: §7.3)

~~~~text
Proving 51C-R6 found a defect in the interface-value lowering, not in the
dispatch boundary: initializing an interface-typed `write` local by move from a
concrete-typed named local (`let s = S(7); let write r: R = s;`) produced a
corrupt value — the single-value coercion was skipped on this path. (An
interface-typed source, `let s: R = S(7); let write r: R = s;`, materialized
correctly.) The C backend rejected the generated assignment (`incompatible
pointer types assigning to 'tn_iface *'`), and LLVM built a binary that faulted
at the first dynamic call. Construction from a temporary
(`let write r: R = Source(0)`) and parameter coercion dispatch correctly on
both backends, which is the shape `io_dispatch_boundary.tn` pins. **Fixed:**
the bare-local binding path in MIR lowering now routes whole-local sources
through the §5.6 single coercion point (this also repairs the identical bare
`read`-local hole); identity coercions keep the prior in-place alias, and the
emitted MIR for previously-working shapes is unchanged (locked by
`interface_value_write_local.tn` + its both-backend differential). **Fixed:**
the split is `read`/by-value projections coerce through a temp (no write-back
is owed, so dispatch goes through the itable; locked by
`interface_value_read_projection.tn` + its differential), while `write`
projections that would re-type are rejected with the existing E0301
binding-formation code (locked by `interface_value_write_projection.tn`).
Identity projections keep the in-place alias. Owner: the interface-value
lowering (Phases 24/27).
~~~~

### §8 — Phase 51 ready-set audit (2026-09-30) (origem: §8, após a tabela de incrementos)

~~~~text
**Phase 51 ready-set audit (2026-09-30).** The specified (ready) set is landed: 51A's authority surface
with the entry rule (I2 rev 2), 51B's portable option set and its validation (I3a rev 3), and 51C's
byte/codec I/O - the contract, the completion algorithms, `BufReader`/`BufWriter`,
`read_to_end`/`read_all`, `copy_to`/`copy_into`, the `Decoder`/`Encoder` adapters with the built-in
pair, and the inventory's naming surface including the fluent one-shot entries (Phase 50 I5 + Phase 51
revs 10-12).

What remains is **not** ready-set work: I1b (the authority checks) needs P51-08's remaining halves,
I2's provider and grant/lifetime semantics need a real provider behind the handles, I3 needs the
confinement backends and the secure-root gate (P51-10/P51-16, P51-11-R1), I4's streaming spelling is
barred by **E0301**, I5 (51D) needs the process signature set, and the Design 14.5 lending iteration
is explicitly deferred and excluded from the MVP (6). Each carries **no normative rule** in this
specification, so implementing one means writing its rules first - which is why the phase stays
**Partial** at the ready-set boundary rather than being reclassified the way Phase 50 was.
~~~~

### §8 — I1 is landed (origem: §8, após o trace de conformidade)

~~~~text
**I1 is landed; I1b and I2's remaining halves are not.** The authority-surface checks (no
ambient provider, `scope_path` grants nothing, import side effects) still have nothing to
violate, and the entry/authority rules that *are* testable are covered above. The bootstrap
half of I2 landed at rev 2; a real provider behind the handles remains.
~~~~

## 8. Histórico de revisões

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 14 (status: **P51-19** closes - 51C-R6 (§2.8) fixes the dispatch boundary (non-generic `Reader`/`Writer`/`ReadAt`/`WriteAt` methods dispatch dynamically through an interface value; the generic owned-buffer surface stays static-only in `alloc.io` with no erasure), proven by `io_dispatch_boundary.tn` with the generic refusal as **E2506**; the named-local interface-value materialization defect found on the way is recorded in §7.3; the phase stays Partial. rev 13 (status: the **ready-set audit** in 6 records that the specified set is landed (51A, 51B's portable options, and 51C including the inventory's fluent one-shot entries) and that every remaining increment carries no normative rule - so the phase stays Partial at the ready-set boundary; 7.1's closing paragraph, the 51C slice row and the I4a row are corrected accordingly. rev 12 lands the inventory's **write side** - `writer.encode_all(.codec, capacity, input)` on `Writer<EncodeError>` with `EncodeAllError<E>` and the same two domain-split drivers - and records two extension-receiver gaps found while writing it: a `write self` extension on an interface-value receiver never resolves, and a `write`-bound receiver binding does not admit a `read self` one. rev 11 lands the inventory's **fluent one-shot entry** - `reader.decode_all(.codec, capacity, out)` on `io.Reader<DecodeError>`, where the contextual value names the codec and the codec stays in the call's own frame, with `DecodeAllError<E>` and the two domain-split drivers; the *streaming* erased shape stays refused by **E0301**, and a qualified nested generic type argument in an expression-position type group is recorded as a Phase 01 grammar gap. rev 10 records the codec inventory's default constructors (`X.new()` as an associated function per shipped codec, used through the owning adapter and the step engine) and the two verified blockers a single `Codec`-valued selector meets - the domain marker splits (`Utf8Text` vs `Bytes`) and a *returned* erased interface value is **E0301** by the interface-value escape rule; the sound routes are a trusted constructor over stable storage or per-codec typed use. rev 9 records **P51-09**'s grammar blocker closed - Phase 46 rev 18 lands the `.Variant` construction shorthand, so the contextual codec value `file.decode(.base64)` parses and the expectation selects the variant; what remains for the increment is the inventory's own naming surface (a `Codec` value type with the fluent extensions); rev 8: the integer width conversions are complete — Phase 52 52B's narrowing half lands (`docs/plans/CHANGELOG.md`), so the conversion §7.2 recorded as missing in both directions exists: a *narrower* target is a runtime range test whose failure is `none`, never a diagnostic, which retires the **E3003** trigger the widening slice had left in place. The landed `utf16_le` codec is unchanged — it derives each emitted byte from the unit's own two bytes, which needs no conversion at all, and the checked narrowing would cost an unwrap per byte — and §7.2's residual narrows to the *implicit* proof-based narrowing of Design §20–22 (P52-09); rev 7 (the UTF-16LE inventory entry lands — the first whose unit is wider than a byte, and the one rev 6 recorded as blocked: `alloc.encoding` ships `Utf16LeDecoder`/`Utf16LeEncoder`, unblocked by Phase 52's 52B widening slice (§7.2), which supplies the only conversion the unit assembly needs — a `u8` widens to `u16` exactly, so the two bytes of a code unit assemble into the unit the surrogate tests need. Decoding is little-endian with no BOM handling (a leading U+FEFF is a code point like any other), combines a surrogate pair into one code point and emits its UTF-8, and is strict: an unpaired or out-of-order surrogate is `InvalidInput`, an odd trailing byte or a pair the stream ends inside is `IncompleteInput`. Encoding is the direction back over the `Utf8Text` marker, and both are incremental — each holds the unit, or the partial UTF-8 sequence, in flight, so a chunk boundary may fall inside one, which the fixture's one-byte-at-a-time adapter case exercises. The bytes written come from the unit's own two bytes: a *narrowing* conversion is still 52B-R2's, so the bit arithmetic stays inside `u8` (`alloc_encoding_utf16_le_differential` `1652195169322617242401591521282022022012012650223302172324612160222199765240195`)); rev 6 (the hex inventory entry lands — `alloc.encoding` ships `HexDecoder`/`HexEncoder`, lowercase and byte-clean (no value ever leaves `u8`): two characters per byte, strict decoding (an odd count at the end is `IncompleteInput`, a character outside the alphabet is `InvalidInput`), and a stateless encoder that fills whatever room the output region has (`alloc_encoding_hex_differential` `1254545061021142111202201`); and the inventory’s next entry, `utf16_le`, is **blocked and recorded** (§7.2): assembling a 16-bit unit from two bytes needs an integer width conversion, and the language has none — `try_cast` is same-width only (**E3003** “between different widths is not implemented”) and the `as` cast form does not parse, so a codec over 16-bit units cannot be written until Phase 52’s construction-cast slice provides width conversions); rev 5 (the built-in base64 codec pair lands — `alloc.encoding` ships `Base64Decoder`/`Base64Encoder`, the first entries of the codec inventory Design §8.2 names: the decoder is incremental (it holds the quantum in flight, so a chunk boundary inside one is fine) and strict (a byte outside the standard alphabet, a padded quantum that is not the stream’s end, a stream ending mid-quantum, and a non-zero trailing bit are all `InvalidInput`, with `IncompleteInput` for the truncated tail), and the encoder emits the padded tail from `final`, which is the §8.5 finalization obligation `Encoder.finish` carries; recorded policies: the standard alphabet only (no URL-safe variant), whitespace is not skipped, and decoding is canonical; `alloc_encoding_base64_differential` (`890121490103616141095661610211411022111201201202201610297`) covers both padding shapes, all four rejections, and the adapter driving the decoder one byte at a time; the fluent `.decode(.base64)` spelling and a `Codec.new()` constructor remain P51-09’s); rev 4 (the ready set's conformance trace lands — every rule this document specifies is now traced to the evidence that covers it (the entry rule and the authority carrier to `process_context.tn`/`entry_signature_is_validated`, the byte-I/O rules to `alloc_io_read_to_end.tn`/`alloc_io_read_buf.tn`/`core_io_protocols.tn`/`core_io_completion.tn`, owned settlement to `alloc_io_read_buf.tn`/`alloc_io_buffer.tn`, the portable options to `fs_open_options.tn`), the three rules with no surface to violate yet (provider lifetime, effect summaries, import side effects) are recorded as binding the provider increment instead of being claimed as tested, and the increment's limitations are explicit — a handle is a field-less library struct, so ordinary code can *fabricate* one and the context is zero-initialized with no capability behind it (**L1**/**L2**/**L3** in §6), which the provider increment must close); rev 3 (the 51B portable-option half lands — `std.fs` declares `FsError` (with the two arms the portable rules need: `InvalidOptions` and `InvalidMode`; the provider arms arrive with the provider increment) and `OpenOptions` with the validating `OpenOptionsMethods` extension, so the combinations Design §4.4 / freeze item 7 fixes — `truncate` and `append` require `write`, `create_new` conflicts with `truncate`, and a request with no access at all is invalid — are rejected *before* any platform open as `InvalidOptions` rather than a target errno (`fs_open_options.tn`, both backends `0011110`); the confined `FsRoot`/`Dir` operations, path encoding and the one-shot helpers remain blocked on P51-10/P51-16/P51-11-R1); rev 2 (the 51A bootstrap slice lands — `std.context.ProcessContext` plus the three authority handles (`FileSystemAuthority`/`ProcessAuthority`/`EnvironmentView`) exist as field-less library handles, a *built* program's `main` may take exactly one `ProcessContext` and the runtime hands it a zero-initialized one (the MVP grants no capability, so nothing is reachable through the handles yet), the entry signature is validated as **E5101** (a check-only run keeps accepting a parameterized `main`, which two existing directive fixtures rely on), and an older-phase C-backend gap was filled on the way: a field-less struct zero-initialized as `{0}` is invalid C, so an empty aggregate now carries a placeholder member — the closure-environment rule — and zero-initializes with `{}`; `process_context_differential` `7` and `entry_signature_is_validated` lock it); drafted from the frozen Design `typednative_phase_51_os_filesystem_process_library_rev5.md` and Feature Plan `phase-51-os-filesystem-process-library-plan.md`; the portions the Plan marks ready are specified, the blocked ones are recorded rather than invented)
~~~~

## TLS client/server delivery (2026-11-30)

The public rev47 contract is unchanged. OpenSSL 3.5.9 replaces the Mbed TLS feasibility candidate because of the latter's fixed certificate/handshake limits. Client/server integration over generic Transport and immutable caller-supplied verification time is implemented and validated on Windows/Linux, with GC/no-GC, the full current-source Windows gate and recorded performance evidence. Final acceptance and retained intermediate snapshots: [TLS integration record](net-tls-implementation.md). Phase51 remains Partial; filesystem/process revisions are tracked separately above. The subsequent [prepared-provider gate](net-prepared-provider-gate.md) records its exact source snapshot and platform scope.
