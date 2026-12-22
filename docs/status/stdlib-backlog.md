# Biblioteca padrão do TypedNative

## Levantamento em `ccff8b4c` na main — 21/12/2026

**Atualização da [Fase 64 I4](phase-64.md)** — As matrizes locais de
propriedade, diagnósticos e I/O passaram. Falta registrar os jobs hospedados
de rede, HTTP/2 e FMA nativo em Linux. O levantamento abaixo mantém a
referência histórica da revisão original.

O [catálogo](../../crates/resolve/src/stdlib.rs) da revisão contém 62 entradas
de implementação, sendo 20 de `core`, 10 de `alloc` e 32 de `std`. Os nomes
`std.http` e `std.net.http` compartilham uma entrada. A revisão considera o
código versionado. Resultados anteriores são identificados pela matriz de
origem. Mudanças locais do compilador, GC e TLS ficam fora dessa evidência.

### Entregas concluídas desde o levantamento anterior

| Área | Evidência | Limite da validação |
| --- | --- | --- |
| [Matemática](math-linux.md) em `9ce3c3c0` | 130 casos em quatro perfis. Foram 316 execuções em QEMU e 204 verificações de diagnóstico no host para Linux. | O QEMU local usou `max,-fma` por uma divergência reproduzida também em C. A Fase 64 confirmou FMA com CPU do host no Ubuntu via WHPX. Falta registrar a execução hospedada. |
| [Fase 51](phase-51.md) em `ccff8b4c` | 19 suítes do driver e uma comparação de saída da CLI por perfil. Foram 80 verificações no Windows e 80 no Ubuntu 24.04.5 com glibc 2.39 em QEMU. | São contagens de suítes e CLI. Não incluem o estresse opcional. Os 15 testes nativos do Windows e `async_events` nos quatro perfis Linux passaram separadamente. |

As duas matrizes cruzam `-O0` e `-O2` com GC e sem GC. O
[executor da Fase 51](../../scripts/test_phase51.py) compara a saída de
`std_cli_parser.tn`. O teste separado de opções longas e escopo de
monitoramento permanece na fila abaixo.

### P0 — correção e perda de dados

Nenhuma falha bloqueante confirmada nesta revisão. Reabrir P0 para descarte
inválido, vazamento reproduzível sem GC, corrupção, perda de dados, erro
numérico silencioso, bloqueio ou violação de prazo e cancelamento.

**Revisão do relato de vazamento em `core.mem.black_box`.** Em Windows x64
com o compilador de `ccff8b4c`, medimos a diferença nos contadores antes e
depois do retorno de funções auxiliares. Os resultados sem GC foram iguais
em `-O0` e `-O2`. Cada célula mostra alocações/liberações.

| Valor | Sem chamada | Retorno atribuído | Resultado descartado | Identidade genérica descartada |
| --- | ---: | ---: | ---: | ---: |
| `String` com o texto `owned` | 2/2 | 3/3 | 3/3 | 3/3 |
| `JsonValue` de `{"k":[1,2,{"str":"abc"}],"b":true}` | 13/13 | 14/14 | 14/14 | 14/14 |

Descartar o retorno com `black_box(s)` ou `black_box(move s)` deu o mesmo balanço. Com GC, a
contagem de alocações foi igual e o contador de liberações ficou em zero
como previsto por [core.mem](../../crates/resolve/src/stdlib.rs). A alocação
extra também ocorreu em `identity<T>(move v: T): T { return v; }`. A causa
ainda não foi isolada. A amostra pequena não resolve o relato original
sobre o DOM de `twitter.json`.

### P1 — três incrementos locais validados no I4

1. **Propriedade e descarte em Linux.** Estender
   [test_map_linux.py](../../scripts/test_map_linux.py) e o
   [executor de coleções](../../scripts/map_linux/run.sh) com as variantes
   de [stdlib_ownership.rs](../../crates/driver/tests/stdlib_ownership.rs).
   Rodar `shared_ownership` e `shared_parallel_map` com `Mutex` e `RwLock`,
   além de `sync_closure_slots`, `iterator_ownership` e `string_view_valid`.
   Comparar saída e ordem de descarte, conferir os contadores onde o teste
   os fornece e exigir balanço sem GC. Manter o caso paralelo com quatro
   workers. Incluir os arquivos nos gatilhos de [CI](../../.github/workflows/collections-linux.yml).
2. **Rejeições de empréstimos e efeitos.** Reutilizar as expectativas do
   mesmo driver para as 11 fontes negativas de `Shared` (3), `String` (1),
   `Array` (2) e `ConcurrentMap` (5), além dos casos gerados de iteradores
   e efeitos. Testar mutação durante a leitura, escape, acesso após movimento,
   I/O e suspensão nos callbacks. Exigir o código de erro esperado, linha
   quando especificada, ausência de binário e nenhum erro interno. Separar
   as verificações de compilação das execuções na VM, como na matriz de matemática.
3. **I/O, caminhos e opções da CLI.** Incluir os quatro programas
   `core_io_*`, seis `alloc_io_*` e três `path_*` de
   [tests/layers](../../tests/layers), todos com saída de referência.
   Somar [cli_watch_options](../../crates/driver/tests/cli_watch_options.tn)
   e a rejeição [E0201](../../tests/layers/std_io_error_is_not_forked.tn).
   Por sistema, são 56 execuções e quatro rejeições em quatro perfis.
   Conferir leituras parciais, preservação do buffer em erro, codecs de
   caminhos, declarações duplicadas da CLI e escopo de `watch`.

**Validação externa pendente.** Registrar execuções hospedadas dos workflows
de [processos e rede](../../.github/workflows/process-net-linux.yml) e
[matemática](../../.github/workflows/math-linux.yml), com revisão e resultados.
O checkout local segue sem remoto. O workflow fixa o SHA-256 do h2spec. A [conformidade local](stdlib-validation.md)
já tem resultados próprios.

### P2 — melhorias orientadas por evidência

| Área | Trabalho restante e critério para avançar |
| --- | --- |
| Memória e tempo | Repetir a comparação de `black_box` com o mesmo `twitter.json`, normalizar por leitura e verificar crescimento de blocos vivos. Incluir [tests/time](../../tests/time) com expectativas de contadores específicas de cada modo de memória. |
| Processos e concorrência | Medir [pidfd e fallback](subprocess-backlog.md) em Linux físico, CPU e p99 de cancelamento. A criação nativa e a coleta final podem ultrapassar o prazo. Medir rajadas de [Channel](channel-async.md) e chaves concentradas de [ConcurrentMap](concurrent-map.md) antes de alterar espera ou locks. |
| Dados e coleções | Comparar busca linear e índice em objetos JSON/TOML grandes, com aliases, duplicatas e falha tardia. Medir memória da ordenação estável. O [ensaio anterior](stdlib-integration.md#coleções-e-formatos) favoreceu a busca linear em objetos pequenos. |
| Texto e datas | Repetir [Unicode, locale, ICU e fusos](text-linux.md) em atualizações de dados. A colação depende da ICU do sistema. A segmentação sobre um texto completo já é incremental. Receber blocos separados é outra extensão. |
| Observabilidade | Medir contenção, descarte e perdas nos [destinos de log](log-backlog.md). A [validação de disco cheio](data-linux.md) cobre recuperação. Erros tardios de sincronização e durabilidade após queda de energia continuam sem evidência. |
| Rede | Manter [HTTP/2](http2-backlog.md) em manutenção. Medir saturação e justiça entre streams antes de ampliar o pool. |

**Em espera até haver demanda.** Novas regiões, segmentação entre blocos,
YAML incremental, trailers e produtores HTTP/2 sem reenvio, HTTP/3,
exportadores externos, métricas compartilhadas, `BinaryHeap`, `StringBuilder`,
`ByteBuffer`, criptografia geral, `BigInt` e `Decimal`. Protocolos de formatação
e derives de igualdade e hash exigem decisão de linguagem. A física permanece
nas bibliotecas dedicadas.

## Levantamento histórico em `81638839` na main

**Próximo passo recomendado — automatizar a matriz Linux de `std.math`.**
Os testes e as saídas de referência já existem. Começar pelos 29 casos
de `tests/layers/math_*.tn` e depois incluir os 101 de `tests/vectors`
que importam `std.math`. A prioridade subiu porque os três trabalhos
de validação anteriores foram integrados e agora há um recorte mensurável
sem dependência de novos recursos da linguagem.

A revisão considera os arquivos versionados em `81638839`. O
[catálogo](../../crates/resolve/src/stdlib.rs) contém 20 entradas de
`core`, 10 de `alloc` e 32 de `std`, contando `std.http` e
`std.net.http` juntos. A contagem dos testes vem do código e das diretivas.
Os resultados de execução abaixo são da [última validação](stdlib-validation.md).
Alterações locais do compilador, GC e provedor TLS ficam fora desse resultado.

### P0 — falhas bloqueantes

Nenhuma falha bloqueante da biblioteca foi confirmada nesta revisão.
Reabrir como P0 qualquer reprodução de perda de dados, acesso ou descarte
inválido, erro numérico silencioso, bloqueio sem progresso ou desrespeito
ao contrato de cancelamento e prazo.

O [isolamento por checkout](../../scripts/cargo_checkout.py), o bloqueio
por chave do OpenSSL e a extensão da matriz Linux de TLS entraram em
`81638839`. A segunda execução geral no Windows registrou **3.113 aprovações,
zero falhas e 9 ignorados**. O teste final de pipelines foi recompilado e
validado separadamente. O h2spec passou 146/146 em cada uma das oito
combinações por sistema no Windows e no Linux via QEMU. A compilação
concorrente do OpenSSL reduziu as escritas dos processos em 50,0% no
cenário medido.

### P1 — fechar lacunas de validação

| Ordem | Entrega | Critério de conclusão |
| --- | --- | --- |
| 1 | **Matemática escalar e vetorial no Linux** | Reutilizar [linux_matrix.py](../../scripts/linux_matrix.py), [QEMU](../../scripts/qemu_linux.py) e as saídas versionadas. Conferir os quatro perfis com GC e sem GC em `-O0` e `-O2`. Cobrir limites inteiros, NaN, zero com sinal, matrizes, rotações e convenções de câmera. Publicar a seleção de casos e os resultados por perfil. |
| 2 | **FS, ambiente, CLI e sinais** | Estender [test_phase51.py](../../scripts/test_phase51.py), que descobre 19 suítes `os_*.rs` e seleciona o modo de memória. Tornar a otimização explícita nas compilações TypedNative e incluir [std_cli_parser.tn](../../tests/layers/std_cli_parser.tn) à parte. Exercitar no Windows e Linux glibc confinamento, links, permissões Unix onde aplicáveis, escrita atômica, locks, walk/watch, ambiente, stdio e sinais. Distinguir casos exclusivos de plataforma e preservar os testes de empréstimo e coleta. |
| 3 | **Confirmar a execução hospedada de processos e rede** | Executar o [workflow](../../.github/workflows/process-net-linux.yml) num runner Linux com Cargo nativo e registrar a revisão, os dois níveis de otimização e os resultados. Rodar a conformidade opcional com o SHA-256 fixado no workflow. A validação em QEMU já cobre os dois modos de servidor. O checkout local não tem remoto configurado. |

#### Escopo reproduzível de matemática

| Seleção | Saída esperada | Falha em execução | Rejeição estática | Total |
| --- | ---: | ---: | ---: | ---: |
| [layers](../../tests/layers) com nome `math_*.tn` | 23 | 4 | 2 | 29 |
| [vectors](../../tests/vectors) com import de `std.math` | 52 | 0 | 49 | 101 |
| Total | 75 | 4 | 51 | 130 |

Os 75 casos positivos têm arquivo `.expected`. Os quatro casos
`runtime-fail` precisam compilar e terminar com erro, conforme o
[contrato do driver](../../crates/driver/tests/codegen.rs). Uma falha de
compilação ou um timeout do executor não satisfazem esse contrato.
São **316 execuções previstas** em quatro perfis e **51 verificações
estáticas** de diagnóstico, feitas uma vez para o alvo. O filtro por nome
inclui [math_trunc](../../tests/layers/math_trunc.tn), que usa o intrínseco
sem import. Os dois testes de resolução de nomes em `tests/modules`
continuam na suíte geral. Reutilizar os binários e a imagem-base entre
execuções e manter os temporários no disco de trabalho.

A [Fase 51](phase-51.md) já registra a matriz com musl. A execução mais
recente com glibc verificou os pipelines com `pidfd` e fallback forçado.
O job atual de processos testa uma seleção de alvos nativos, empréstimos
e pipelines. Ele ainda não executa as 19 suítes completas.

### P2 — melhorias que dependem de medição

- **Processos e concorrência.** Repetir o [benchmark de pidfd](subprocess-backlog.md)
  em Linux físico, separando CPU, p99 de cancelamento, criação de workers
  e pico de buffers. Medir a dispersão em rajadas no [Channel](channel-async.md)
  e a distribuição de chaves no [ConcurrentMap](concurrent-map.md) antes de
  trocar a estratégia de espera ou os locks.
- **Dados e coleções.** Comparar índices com busca linear em objetos
  grandes de JSON e TOML, incluindo aliases, escapes, duplicatas e erros
  tardios. O [ensaio com oito booleanos](stdlib-integration.md#coleções-e-formatos)
  favoreceu a busca linear. Medir memória temporária da ordenação estável
  antes de alterar o algoritmo. A migração de [RawColumn](../plans/self-hosting-s2-s6-subplan.md)
  é um trabalho interno independente da disponibilidade de `Array<T>`.
- **Texto, datas e formatos.** Repetir a [conformidade com e sem ICU](text-linux.md)
  ao atualizar Unicode, dados regionais e fusos IANA. Manter as regressões
  de regex, encoding, YAML, CSV e [serialização tipada](serde-backlog.md).
- **Observabilidade e rede.** Medir contenção e perda de eventos nos
  [destinos de log](log-backlog.md), preservando a recuperação de disco
  cheio. Medir saturação e justiça entre streams antes de ampliar o
  [pool HTTP/2](http2-backlog.md).

**Em espera até haver demanda.** Novas regiões, segmentação entre blocos,
YAML incremental, trailers, produtores HTTP/2 sem possibilidade de reenvio,
HTTP/3, exportadores externos, métricas compartilhadas, `BinaryHeap`,
`StringBuilder`, `ByteBuffer`, criptografia geral, `BigInt` e `Decimal`.
Protocolos de formatação e derives de igualdade e hash exigem decisão de
linguagem. Física fica nas bibliotecas dedicadas.

## Validação dos três P1 após `7355b27c`

O [relatório de validação](stdlib-validation.md) registra a execução
com artefatos isolados por checkout, a coordenação de builds concorrentes
do OpenSSL e a matriz de propriedade, cancelamento e conformidade TLS
no Windows e no Linux. A compilação concorrente da mesma chave passou de
duas para uma e reduziu as escritas dos processos em 50,0% no cenário
medido. A execução hospedada do workflow Linux ainda depende de CI.

<details>
<summary>Levantamento histórico de 7355b27c, anterior à validação acima</summary>

## Levantamento em `7355b27c` na main

**Próximo passo recomendado.** Confirmar a suíte geral em uma única execução
sobre o commit, com diretório de artefatos exclusivo desse checkout. Na
última execução, o Cargo reutilizou um runtime de outra árvore. Isso impediu
que os testes de GC exercitassem o código que pretendiam validar. Repetir
a partir de uma base reproduzível permite separar falhas da biblioteca de
diferenças entre ambientes.

### P0 — bloqueadores funcionais

Nenhum confirmado na stdlib nesta revisão. O [snapshot de efeitos](../../crates/driver/tests/alias_dump.rs)
foi corrigido em `7355b27c`. Ele compara duas saídas completas, fixa a ordem
e os IDs relativos das funções e confere os efeitos de leitura e escrita.
O mesmo commit corrigiu o falso `E1001` no empréstimo de valores de enums
em padrões aninhados e manteve a rejeição de escritas por `read`.

A execução geral anterior no Windows teve 3.112 aprovações, 26 falhas e
9 testes ignorados. As 26 falhas e os dois alvos de documentação com erros
passaram nas reexecuções. Ainda falta um resultado integral em uma única
árvore limpa. Perda de dados, acesso inválido, descarte incorreto ou quebra
de prazo e cancelamento voltam a P0 se reproduzidos.

### P1 — validação e confiabilidade

| Ordem | Pendência verificada | Critério de conclusão |
| --- | --- | --- |
| 1. Isolamento do build | A árvore local tem alterações de GC e do provedor TLS fora de `7355b27c`. Compartilhar o mesmo diretório de artefatos entre fontes diferentes já misturou versões. | Usar um `CARGO_TARGET_DIR` estável por checkout no disco de trabalho. Verificar o caminho de `tn` e executar `cargo test --locked --release --workspace --no-fail-fast` sobre os arquivos do commit. Registrar ignorados e resultados dos testes de documentação. Validar as mudanças locais separadamente. |
| 2. Compilação de TLS sob concorrência | A [suíte async](../../crates/driver/tests/tls_async.rs) separa compilação e execução. Em [OpenSSL](../../crates/link/src/tls_provider/openssl.rs), a versão commitada permite que processos com a mesma chave façam a compilação em paralelo. O bloqueio por chave está apenas na árvore local. | Validar e integrar separadamente a coordenação por chave. Com cache vazio e dois processos, exigir uma compilação, recuperação após falha e progresso independente para chaves distintas. Medir gravações e repetir os testes de TLS sem ampliar prazos de rede. |
| 3. Linux nativo | O [workflow](../../.github/workflows/process-net-linux.yml) cobre HTTPS com o filtro `https_`. Esse filtro deixa de fora `owning_transport_error_*` e o alvo `tls_async`. O [relatório](network-matrix.md) registra a execução Linux em QEMU com compilação cruzada. | Incluir os casos de propriedade, descarte e cancelamento no job nativo e registrar uma execução do commit com GC e sem GC em `-O0` e `-O2`. Evitar repetir a matriz interna de `tls_async` em cada perfil. Executar o job opcional de h2spec separadamente e conferir 146/146 por combinação. |

### P2 — portabilidade, manutenção e desempenho

- **Matemática.** As matrizes Linux específicas ainda não cobrem os 29
  programas `tests/layers/math_*.tn` (23 de saída, quatro de falha em
  execução e dois de rejeição na compilação), nem os casos em
  [vectors](../../tests/vectors) que importam `std.math`. Reaproveitar
  [linux_matrix.py](../../scripts/linux_matrix.py), começando por limites
  inteiros, NaN, zero com sinal e convenções de câmera. Verificar as
  rejeições estáticas uma vez e as saídas nos quatro perfis.
- **Processos.** Repetir o [benchmark de pidfd](subprocess-backlog.md)
  em Linux físico. Medir CPU, latência de cancelamento, custo de criação
  dos workers e pico de buffers antes de introduzir um pool.
- **Channel.** Se houver demanda por rajadas, investigar a dispersão do
  p99 entre participantes com 64 vagas e os custos da varredura de esperas
  no executor. Comparar com o [benchmark atual](channel-async.md).
- **Dados e coleções.** Comparar busca linear e índices em JSON e TOML
  com objetos grandes, aliases, escapes, duplicatas e erros tardios.
  O [caso com oito booleanos](stdlib-integration.md#coleções-e-formatos)
  favoreceu a busca linear. Medir outras distribuições de chaves no
  [ConcurrentMap](concurrent-map.md) antes de trocar os locks. Investigar
  memória temporária de ordenação estável se houver pressão medida.
- **Texto, datas e demais módulos.** Manter a [conformidade com e sem
  ICU](text-linux.md) ao atualizar Unicode, fusos IANA e dados regionais.
  Preservar as regressões de codecs, regex, FS, permissões, CLI, ambiente,
  relógios, threads, paralelismo, bibliotecas dinâmicas, testes, matemática,
  aleatoriedade, tracing e métricas. A evolução interna de
  [RawColumn](../plans/self-hosting-s2-s6-subplan.md) é independente da
  disponibilidade de `Array<T>`.
- **Observabilidade.** Manter os testes de disco cheio e de descarte
  de filas. Medir contenção e perda de eventos antes de ampliar a
  concorrência dos [destinos de log](log-backlog.md).

**Sob demanda.** Manter em espera novas regiões, segmentação entre blocos
de entrada, YAML por blocos, trailers, várias sessões HTTP/2 por origem,
HTTP/3, exportadores externos, métricas compartilhadas, `BinaryHeap`,
`StringBuilder`, `ByteBuffer`, criptografia geral, `BigInt` e `Decimal`.
Protocolos de formatação e derives de igualdade e hash dependem de
decisão de linguagem. Física permanece nas bibliotecas dedicadas.

</details>

## Validação dos três P1 após `430ecd40`

Os [uploads HTTP/2](network-matrix.md#uploads-http2-após-430ecd40) e os
[pipelines](subprocess-backlog.md#regressão-sem-pidfd) passaram no Windows
e no Linux via QEMU com GC e sem GC em `-O0` e `-O2`. A suíte de uploads
cobre reenvio, falhas de leitura, orçamento de tempo e cancelamento com
janela esgotada. A matriz Linux força também a espera adaptativa de
pipelines e verifica sua seleção. A execução de Cargo em um host Linux
nativo continua sem registro nesta revisão.

### Catálogo e entregas anteriores

O [catálogo da revisão](../../crates/resolve/src/stdlib.rs) tem 20 entradas
de `core`, 10 de `alloc` e 32 de `std`. A contagem trata `std.http` e
`std.net.http` como uma entrada. Esta revisão compara código, testes,
automação e resultados registrados. As medições são das respectivas
entregas, sem presumir uma nova execução de todas as suítes.

### O que saiu da fila

- **Rede.** A [matriz de rede](network-matrix.md) de `fc4b66ce` cobre
  TCP, UDP, DNS, HTTP, WebSocket e TLS. As cinco suítes HTTPS passaram
  no Windows e no Linux via QEMU com e sem GC em `-O0` e `-O2`. O h2spec passou
  146/146 em cada combinação de sistema, otimização, GC e servidor
  sync/async, com adaptador TLS. Os testes diretos com Node verificaram
  ALPN e retorno a HTTP/1.1. O [workflow](../../.github/workflows/process-net-linux.yml)
  inclui os testes de transporte e aplicação. A conformidade externa
  continua opcional.
- **Upload HTTP/2.** Em `430ecd40`, o [cliente](../../crates/resolve/src/std_http2.tn)
  passou a enviar arquivos e multipart em blocos de até 16 KiB, respeitando
  o crédito da conexão e do stream. O [teste com Node](../../crates/driver/tests/tls_fixtures/http2.tn)
  passou no Windows com e sem GC em `-O0` e `-O2`. Cobre conteúdo binário,
  arquivo vazio, multipart, recusa com reinício, prazo sync, cancelamento
  async, resposta 413 e retorno a HTTP/1.1. Produtores não reiniciáveis
  seguem fora da API. Ver [limites e regressões](http2-backlog.md).
- **Processos.** O Windows usa I/O sobreposto e observa os handles dos
  filhos. O Linux usa `pidfd` com alternativa adaptativa. A
  [correção da coleta](pipeline-flow.md#cancelamento-compartilhado-no-linux)
  reduziu o p99 com 32 pipelines de 30,467 para 10,830 ms frente a
  `1808a6e0`. A CPU do pai em rajadas ficou em 8,26% de um núcleo
  contra 30,44% com a espera adaptativa. Nos 12 pares adicionais o
  p99 ficou em 10,480 e 10,512 ms respectivamente. A matriz passou
  em 20 casos no Linux via QEMU e oito no Windows. Manter esses casos
  como regressões e voltar a processos se surgir uma falha reproduzível.
- **Channel assíncrono.** A [análise e os resultados](channel-async.md)
  mostram p99 de 4,60 µs nos dois sentidos com quatro participantes e
  capacidade 1. O canal acorda um inscrito por transferência e repassa
  notificações abandonadas. O fechamento continua acordando todos.
- **Log.** O [teste de disco cheio](data-linux.md#disco-cheio-no-qemu)
  passou nos quatro modos no QEMU. O teste usa um volume de 64 KiB e
  confere ENOSPC, flush, contadores, rotação, retenção e recuperação.
- **JSON e TOML.** A [regressão de serialização tipada](serde-backlog.md#matrizes-genéricas-e-erros-de-conversores)
  cobre `Matrix<T, N>`, aliases em grupos `flatten`, erros de conversores
  manuais e descarte parcial. A correção está no parser de tipos.

## Histórico em `e2f09402`

<details>
<summary>Prioridades anteriores à validação de rede e à revisão de pipelines</summary>

O [catálogo](../../crates/resolve/src/stdlib.rs) tem 20 entradas de `core`,
10 de `alloc` e 32 de `std`. O alias `std.http` compartilha a entrada de
`std.net.http`. A análise considera a versão no Git, sem depender das
alterações locais do compilador ou do provedor TLS. Os [resultados da
integração](stdlib-integration.md) cobrem os commits `88ee709f`, `ad2c3cf7`
e `e2f09402`. As prioridades do levantamento anterior são históricas.

**Próximo passo recomendado — fechar a validação de rede no Linux.**
Reutilizar o [workflow existente](../../.github/workflows/process-net-linux.yml)
e os testes de loopback. Começar por registrar o resultado do checkout atual
com o provedor TLS do Linux. Em seguida, ampliar a cobertura nas lacunas
abaixo. Essa etapa independe de uma nova API.

### P0 — validação antes de declarar paridade

A revisão não identificou uma nova falha funcional bloqueante comprovada.
Há uma lacuna de validação entre os sistemas. Os testes nativos de HPACK,
framing e controle de fluxo passaram no Linux via QEMU. A execução recente
de HTTPS com Node e os 146 casos de h2spec em cada uma das quatro
combinações de papel e GC foram registrados no Windows.

1. **TLS, ALPN e HTTP/2 no Linux nativo.** Executar as cinco suítes
   `https_` com Node e o teste externo `http2_conformance`. O
   [helper TLS](../../crates/driver/tests/tls.rs) alterna GC e `--no-gc`
   sem fixar `-O0` e `-O2`. Tornar os dois perfis explícitos nos casos
   críticos de cliente e servidor. Registrar por perfil a negociação de
   protocolo, o retorno a HTTP/1.1, cancelamento, prazo e janelas de fluxo.
   Para h2spec, exigir 146/146 em cada combinação de papel e GC. A execução
   externa usa adaptador local e verifica o SHA-256 fixado no workflow.
   Conferir TLS direto separadamente com Node.
2. **Evitar lacunas na automação.** O job atual seleciona três suítes
   HTTP do driver além de HTTPS. Incluir os testes existentes de cliente,
   servidor, redirecionamento, URL, WebSocket, DNS com cancelamento e
   transportes TCP/UDP. Ampliar os filtros de alterações para
   `crates/driver/tests/net*.rs`, `websocket*.rs`, o provedor TLS em
   `crates/link` e `third_party/tls`. Deixar estresse e ferramentas
   externas em execução separada. Registrar quais testes de fato rodaram.

### P1 — comportamento sob carga e funcionalidades incompletas

| Ordem | Evidência | Critério de conclusão |
| --- | --- | --- |
| 1. [Pipelines](subprocess-backlog.md) | Com 32 pipelines ociosos no Windows, CPU caiu de 47,79% para 6,20% de um núcleo. O p99 de cancelamento passou de 17,188 para 17,520 ms. A espera adaptativa chega a 16 ms. O teste não mede a primeira saída após ociosidade. | Comparar a espera anterior e a atual com 1, 8 e 32 pipelines, rajadas e fluxo contínuo. Medir primeiro byte, p95/p99, bytes/s e CPU. Separar criação, comunicação e coleta. Verificar EOF, saída parcial e cancelamento nos dois sistemas. |
| 2. [Channel assíncrono](../../scripts/bench_collection_tail.tn) | Com capacidade 1, p99 de 135 µs no envio e 144 µs na recepção do lado disputado, com máximos de dezenas de ms. O [runtime](../../crates/runtime-c/src/pool_wait.c) sinaliza todos os inscritos na fila. O custo dessa estratégia ainda não foi isolado. | Medir tempo de espera por participante, despertares sem progresso e tempo do executor com 1, 4 e 32 concorrentes. Testar fila cheia e vazia, fechamento, drenagem, cancelamento e descarte. Só alterar as notificações se o ganho for reproduzível, sem perder sinais ou prejudicar HTTP e log. |
| 3. [Uploads HTTP/2](http2-backlog.md) | O [cliente gerenciado](../../crates/resolve/src/std_http_managed_tls.tn) mantém arquivos e multipart em HTTP/1.1 nos caminhos sync e async. | Enviar por blocos respeitando as janelas da conexão e do stream. Verificar consumidor lento, cancelamento e prazo. Proibir repetição de fontes não reiniciáveis em retry ou redirect. Manter HTTP/1.1 como alternativa. |
| 4. [Serialização tipada](serde-backlog.md) | JSON e TOML já preservam a posição quando a fonte está disponível. Restam casos de nomes especiais de tipos e erros em conversores manuais. | Cobrir nomes como `Matrix<T, const N: usize>`, conversões explícitas, aliases e `flatten`. Confirmar caminho, posição, execução única do conversor e descarte após erro. |
| 5. [Log](log-backlog.md) | Erros de escrita foram testados. Falta validar disco cheio real. | Usar um volume descartável pequeno ou cota em VM. Conferir contadores, retenção, rotação e recuperação sem encher o disco do host. |

### P2 — otimizações e manutenção

- **Processos e I/O.** Usar os resultados de P1 para decidir sobre I/O
  sobreposto no Windows e `pidfd` com alternativa temporizada no Linux.
  Isolar o custo dos workers e o pico de memória antes de compartilhar
  buffers de 32 KiB ou introduzir um pool.
- **Dados.** O teste com oito booleanos favoreceu busca linear (509 ns)
  sobre o plano reutilizado (2.391 ns). A escrita direta em 77 ns cobriu
  apenas esse esquema fixo. Comparar objetos maiores, aliases, strings,
  escapes, duplicatas e erros tardios. Medir TOML separadamente. Preservar
  a validação antes de executar callbacks.
- **Coleções e memória.** O p99 por participante no
  [ConcurrentMap](concurrent-map.md) ficou entre 2,7 e 3,3 µs para uma chave.
  Medir outras distribuições antes de mudar os locks. A ordenação estável
  de 16.384 itens desordenados usa 256 KiB de índices em x64. Comparar
  alternativas apenas se houver pressão de memória. A evolução de
  [RawColumn](../plans/self-hosting-s2-s6-subplan.md) é independente de
  `Array<T>`, que já possui o armazenamento.
- **Texto e tempo.** Manter [Unicode, encoding, regex, locale e fusos](text-linux.md)
  na matriz com e sem ICU quando os dados mudarem. A regra de captura
  em repetições vazias consta da [especificação](../plans/phase-62-regex.md).
  Diferenças documentadas em relação a outros motores não são regressões.
- **Demais módulos.** Manter as verificações de FS, permissões, CLI,
  ambiente, relógios, threads, paralelismo, bibliotecas dinâmicas, testes,
  aleatoriedade, matemática, tracing e métricas. Nenhum P0 adicional
  identificado no material revisado.

**Sob demanda.** Continuam em espera novas regiões, segmentação e YAML
por blocos, trailers, várias sessões HTTP/2 por origem, HTTP/3, exportadores
externos, métricas compartilhadas, `BinaryHeap`, `StringBuilder`,
`ByteBuffer`, criptografia geral, `BigInt` e `Decimal`. Protocolos de
formatação e derives de igualdade e hash exigem decisão de linguagem.
Física fica a cargo de bibliotecas dedicadas.

</details>

## Levantamento original após a revisão 135

Base [Fase 50](phase-50.md), commit `893540ad` na `main` local. O
[catálogo](../../crates/resolve/src/stdlib.rs) tem 20 entradas de `core`,
10 de `alloc` e 32 de `std`, contando `std.http` e `std.net.http` uma vez.
O levantamento compara o conteúdo do commit com o diretório de trabalho,
as especificações e os testes existentes. A presença de um módulo no catálogo
não garante que todas as suas extensões já estejam no Git.

**Primeira etapa na base original — ciclo de vida dos subprocessos.**
A árvore local tem correções e testes que ainda não acompanham o checkout
de `893540ad`. Começar pela duração dos empréstimos, depois fechar a herança
dos descritores e a coleta dos filhos. Manter mudanças de HTTP/2, GC e
compilação incremental fora desses commits.

### P0 — integrar correções de segurança de memória e recursos

| Ordem | Diferença verificada em relação ao commit | Critério para fechar |
| --- | --- | --- |
| 1. Streams e visão do filho | Em `stdlib.rs`, `ChildStdin`, `ChildStdout`, `ChildStderr` e `RunningChild` guardam um `i64`. O código local usa `@borrowed_resource` e devolve empréstimos dos streams. | Integrar com as análises do compilador. Os 11 casos de `os_child_borrows.tn` devem rejeitar escapes e usos inválidos, inclusive após espera, encerramento e suspensão. Manter válidos os usos dentro da vida do filho. |
| 2. EOF, cancelamento e coleta | A correção Linux de herança de descritores com `pipe2(O_CLOEXEC)` e `F_DUPFD_CLOEXEC` e a cobertura de abandono de tarefas em `os_spawn` ainda são locais. | Verificar EOF sem depender do término de outro filho, falha intermediária, saída parcial e cancelamento com consumidor lento. Repetir 1.000 filhos sequenciais e 32 pipelines concorrentes sem filhos pendentes nem crescimento de handles ou descritores. |
| 3. Descarte em usos da stdlib | As regressões `match_payload.rs` (empréstimo mutável do conteúdo de `match`, caso do `Walker`) e `conditional_move_receiver_keeps_its_slot_until_exit` (reatribuição condicional do servidor) ainda estão fora do commit. | Isolar as correções necessárias do compilador com os respectivos testes. Comparar com a base, conferir identidade do valor alterado e exatamente um descarte por proprietário sem GC. Repetir `os_walk` e o servidor com GC. |

São prioridades de integração. A [Fase 51](phase-51.md) registra validações
locais em Windows e Linux. A confirmação final deve usar somente os arquivos
dos commits selecionados, com e sem GC em `-O0` e `-O2`. Este levantamento
não reproduziu falhas novas em texto, dados ou coleções.

### P1 — completar integração, portabilidade e diagnóstico

1. **FS, processos e CLI.** Consolidar as permissões, argumentos e ambiente
   tipados, `CommandBuilder`, `run_piped`, `Pipeline`, pipes e sinais async.
   A [especificação da Fase 51](../plans/phase-51-os-filesystem-process-library.md)
   já inclui a revisão 91. Reconciliar o histórico intermediário e testar
   em conjunto com os atalhos de CLI, `watch` e TLS que já estão na base.
   Documentar separadamente o prazo da operação, o tempo de criação nativa
   e a coleta final, que ainda podem ultrapassar o prazo.
2. **Rede.** A base inclui TCP, UDP, DNS, TLS, HTTP/1.1 e WebSocket.
   Integrar em blocos as políticas de HTTP, proxy, cache, cookies, uploads e
   router, depois HTTP/2 com runtime, ALPN e testes. Há fontes locais como
   `std_http2.tn` e `http2.c` ausentes do commit. A conformidade registrada
   de 146 casos por configuração foi no Windows com adaptador TLS.
   Repetir no Linux, incluindo TLS direto, cancelamento e controle de fluxo.
   Arquivos e multipart ainda seguem por HTTP/1.1. Antes de habilitá-los em
   HTTP/2, testar janelas de envio e proibir reenvio de fontes não reiniciáveis.
3. **Serialização.** Relacionar erros de conversão de JSON e TOML ao trecho
   original quando disponível. Preservar caminho, chave e índice mesmo após
   liberar o documento. Testar aliases, `flatten`, conversores manuais e
   entradas sem posição de origem. Ver [pendências de serde](serde-backlog.md).
4. **Automação.** Complementar as matrizes Linux de texto, dados, coleções e
   serde com processos e rede. Separar testes curtos de estresse e de
   conformidade externa. Reutilizar a imagem-base e os binários por perfil.

### P2 — medir antes de aumentar a superfície pública

| Área | Próxima decisão |
| --- | --- |
| I/O, processos e tempo | Comparar CPU ociosa, despertares e p95/p99 de cancelamento com 1, 8 e 32 pipelines. Avaliar I/O sobreposto no Windows e `pidfd` no Linux com alternativa para kernels antigos. Medir custo dos workers e buffers antes de criar pools. |
| Coleções, tarefas e sincronização | Medir [Channel](#revisão-135--p2) cheio e vazio sob contenção. A medição de fila pronta não cobre esses casos. Medir justiça no [ConcurrentMap](concurrent-map.md) e memória temporária da ordenação estável antes de mudar locks ou buffers. |
| Texto, datas e locale | Manter a [conformidade de Unicode, ICU e fusos](text-linux.md) nas atualizações de dados. Avaliar segmentação entre blocos apenas se a entrada residente limitar o uso. Os visitantes atuais permitem parada antecipada. |
| Formatos | CSV já emite por registro. YAML libera cada documento, mas retém o texto de origem. Avaliar entrada por blocos com um consumidor real. Medir despacho de campos e escrita direta em serde, preservando a validação anterior aos efeitos do callback JSON. |
| Núcleo, alocação e I/O genérico | Reconciliar `RawColumn` e a migração interna de `Array` com o [plano S2](../plans/self-hosting-s2-s6-subplan.md). Separar esse trabalho da API pública. Protocolos gerais de formatação e derives de igualdade e hash seguem como decisões de linguagem. |
| Observabilidade, aleatoriedade e matemática | [Log](log-backlog.md) com [teste de disco cheio](data-linux.md#disco-cheio-no-qemu), tracing explícito, métricas locais, RNG por semente e do sistema e [matemática escalar e 3D](math-backlog.md) já existem. Manter exportadores e funções especializadas condicionados a uso real. Física continua a cargo de bibliotecas dedicadas. |

**Sob demanda.** Novas regiões, métricas compartilhadas, trailers e múltiplas
sessões HTTP/2 por origem, `BinaryHeap`, `StringBuilder`, `ByteBuffer`,
criptografia geral, `BigInt` e `Decimal` permanecem em espera. Para
`std.dynlib`, testes, relógios, threads e paralelismo, manter a cobertura
de regressão. A revisão documental não identificou outro bloqueador nessas APIs.

## Histórico de texto, dados e coleções

As prioridades nas revisões anteriores registram a situação de cada entrega.
O levantamento no topo consolida o trabalho restante.

## Revisão 133 — CSV tipado

O derive de registros planos aceita opcionais, aliases de entrada e padrões
por tipo, literal ou função. O [manual](../../manual/09-stdlib.md#typed-csv-input-and-output)
detalha como distinguir ausência, célula vazia e string vazia entre aspas.

## Revisão 132 — segmentação regional incremental

`visit_segments` e `visit_segments_slice` entregam intervalos UTF-8 um a um.
A parada antecipada dispensa a leitura dos próximos segmentos. A API que
devolve strings continua disponível. Consulte as [medições de memória](text-linux.md#revisão-132--segmentação-incremental).

## Revisão 131 — números não finitos e espera assíncrona

- **YAML tipado.** `yaml.encode` retorna `NonFinite` por padrão. Use `yaml.encode_with<T>(value, .Null)` para solicitar a antiga conversão em nulo. O contrato de JSON não mudou.
- **CSV tipado.** `f32` e `f64` aceitam `nan`, `-nan`, `inf` e `-inf`, inclusive na leitura por blocos. A gramática de `core.parse` continua igual.
- **Channel.** Falhas na inscrição, criação da espera ou resposta do provedor retornam `WaitUnavailable`. O envio devolve o valor. As [regressões](../../crates/driver/tests/channel_wait_failures.tn) injetam as três falhas em builds de teste e verificam a recuperação e a ordem da fila.

## Revisão 135 — P2

O [manual](../../manual/09-stdlib.md) descreve o encoder CSV, a visita de YAML e
os contratos anteriores. Não há troca de API para a ordenação nem para Channel.

### Memória em Windows

O [benchmark da stdlib](../../scripts/bench_stdlib_p2.tn) usa LLVM `-O2 --no-gc`.
Medianas de cinco processos por caso. Amostragem do pico do conjunto de
trabalho do processo pelo Windows a cada 1 ms, incluindo entrada e runtime.
Os números são observações de memória residente e podem variar entre máquinas.

| Cenário | Coletando | Incremental |
| --- | ---: | ---: |
| CSV, 100.000 registros e 5.900.009 bytes escritos | 30,80 MiB | 4,64 MiB |
| YAML, 30.000 documentos | 24,32 MiB | 6,49 MiB |

No CSV, a versão coletora armazena as entradas e o texto final. A incremental
cria uma linha por vez e escreve em um contador de bytes. As duas usam a mesma
formatação. O YAML mantém a entrada inteira nas duas modalidades. A visita
libera uma árvore antes da seguinte e `.Stop` não valida o restante do fluxo.

### CPU em Windows

- **JSON.** [Projeção de contagem](../../scripts/bench_direct_json.tn) sobre
  `twitter.json` de 631.515 bytes, com 100 elementos em `statuses`. Quatro
  rodadas alternadas de 31 amostras por versão, após aquecimento. A mediana
  total caiu de 1.154,95 para 712,30 µs. A mediana do callback caiu de 581,30
  para 353,40 µs. Fora do callback, incluindo pré-validação e finalização,
  caiu de 575,45 para 355,85 µs. Não há árvore para descartar nesta projeção.
  O leitor pula strings simples e números sem montar tokens intermediários.
  Uma passagem única mudaria a ordem entre a validação de entrada inválida e
  eventuais efeitos do callback. Permanecem duas passagens.
- **Array.** A partir de 256 elementos em ordem incorreta, a ordenação
  estável intercala índices e aplica ciclos de permutação. A área temporária
  usa 2 × n índices, 256 KiB para 16.384 itens em x64. Os elementos ficam
  nos locais originais durante as comparações. Se a reserva falhar, permanece a
  inserção binária. A entrada já ordenada não aloca. Os testes incluem
  empates, comprimento ímpar e strings proprietárias.
- **Channel.** 20.000 pares de envio e recepção assíncronos em uma tarefa,
  capacidade 1 e fila pronta. A mediana do lote caiu de 69,04 para 9,14 ms.
  A operação tenta a transferência antes de se inscrever. Quando precisa
  esperar, verifica novamente após a inscrição. O teste de falhas injetadas
  exige que operações prontas funcionem mesmo com o registro indisponível.
  O ganho medido não estima latência sob contenção.

Medianas de dez execuções alternadas por versão, em microssegundos para
`stable_sort_by` com inteiros de 32 bits. Os empates usam 31 chaves.
O limiar de 256 é uma escolha conservadora entre os tamanhos pequenos medidos.

| Itens | Crescente, antes → depois | Invertida, antes → depois | Empates, antes → depois |
| ---: | ---: | ---: | ---: |
| 64 | 2,35 → 1,75 | 2,20 → 2,30 | 3,30 → 3,10 |
| 512 | 8,50 → 0,80 | 33,55 → 15,20 | 44,80 → 21,25 |
| 4.096 | 93,05 → 6,50 | 1.523,00 → 179,60 | 1.285,15 → 227,60 |
| 16.384 | 423,40 → 25,70 | 26.952,20 → 769,05 | 21.712,80 → 988,45 |

### Validação

Windows LLVM e Linux x86-64 glibc via QEMU, com e sem GC em `-O0` e
`-O2`. Foram 56 execuções focadas no Linux, com os três modos de falha
da espera. No Windows passaram quatro testes do driver de JSON, seis de
YAML e CSV e seis de Channel e Array. Os exemplos novos do manual foram
executados no Windows sem GC em `-O0`.

### Próximas decisões

Só ampliar para entrada YAML em blocos se um consumidor precisar descartar
também os bytes do texto original. Medir uma carga de Channel com fila
saturada antes de alterar a política de espera. Manter o mutex de
ConcurrentMap até haver evidência de contenção ou falta de progresso.

## Revisão 134 — resultado da implementação

Base local `a73c3c64`. Não restam P0 reproduzidos neste recorte. A revisão 135 acima registra os experimentos que se seguiram.

### P0 — integridade na ida e volta

- O [parser](../../crates/parser/src/pat_ty.rs) separa os intervalos dos marcadores de tipo adjacentes. Os testes de [opcionais aninhados](../../crates/driver/tests/serde_nested.tn) usam `match` para distinguir os estados. A [Fase 03](../plans/phase-03-type-system.md) restringe `is` sobre opcionais aninhados. A expressão de coalescência não foi modificada.
- O derive de leitura distingue a ausência da chave de um nulo explícito em campos JSON com dois níveis de opcionais. Um opcional simples mantém o comportamento anterior. Em TOML, a camada interna mantém a representação de zero ou um elemento. O gerador rejeita combinações ambíguas de opcionais JSON sem conversor explícito.

| Estado original | Antes, JSON com marcadores separados | Agora, JSON e TOML |
| --- | --- | --- |
| `none` | `none` | `none` |
| `some(none)` | **`none`** | `some(none)` |
| `some(some(7))` | `some(some(7))` | `some(some(7))` |

Antes da correção, os marcadores adjacentes causavam E0301 nos dois derives de leitura. A reprodução original ocorreu em Windows, nos quatro modos. A nova regressão cobre também aliases, direções independentes, valores proprietários e falhas parciais.

### P1 — três entregas

1. O [pacote Linux de dados](../../scripts/test_data_linux.py) agora inclui [o teste de construtores](../../crates/driver/tests/optional_ctor_ownership.tn) no conjunto completo e no focado. O executor confere os valores e os contadores de descarte.
2. Os [erros curtos](../../crates/driver/tests/serde_precision.tn) de JSON e TOML conservam a chave desconhecida mesmo após liberar o documento. Atualize matches exaustivos para `UnknownField`. O erro pode possuir memória.
3. [OrderedMap e OrderedSet](../../crates/resolve/src/alloc_ordered.tn) oferecem `lower_bound`, `upper_bound`, `iter()` e `range(start, end)`. A busca é binária e o percurso emprestado não aloca. O teste de [ownership](../../crates/driver/tests/stdlib_ownership.rs) verifica escapes, armazenamento e mutação.

### Verificação local desta revisão

- Windows LLVM. Passaram os 20 testes de integração de serde, os seis de YAML e CSV e os cinco de texto. A matriz de ownership verificou construtores, ordem, descarte e rejeição de escapes e mutações dentro do laço. As regressões novas rodaram em `-O0` e `-O2`, com e sem GC.
- Linux x86-64 via QEMU com glibc. Foram 28 execuções focadas de serde e coleções, 20 de texto e 64 no pacote completo de dados, além de quatro verificações nativas de CSV. Cada pacote usou os mesmos quatro modos TypedNative. O ensaio preliminar de 32 execuções do pacote focado de dados fica fora dessa soma.
- Os testes de biblioteca do workspace passaram. A rodada não incluiu todos os testes de integração do repositório. O fmt e o Clippy globais apontaram pendências fora dos arquivos alterados nesta revisão.

### Estratégia para o P2 após P0 e P1

| Ordem | Onde medir | Estratégia e critério para avançar |
| --- | --- | --- |
| 1 | Similaridade | Manter o caso antigo como controle. Medir divergência distribuída, entradas desiguais e Unicode. Para Levenshtein, comparar máscaras de bits por escalar com a recorrência exata. Limitar a memória auxiliar e manter o algoritmo atual como referência e alternativa. Validar os limites entre palavras de 64 bits. |
| 2 | CSV e YAML | CSV pode entregar registros a um writer com buffer reutilizável e cabeçalho único. No YAML, visitar e liberar um documento de cada vez. Verificar pico de memória, cancelamento da visita e falha parcial do destino antes de propor mudanças de API. |
| 3 | JSON | Isolar tempo de validação, projeção e descarte sobre o mesmo arquivo. Unir passagens só se o leitor validar os ramos ignorados, profundidade, duplicatas e fim da entrada. |
| 4 | Ordenação estável | Comparar inserção binária e merge estável com armazenamento reutilizável em sequências crescentes, invertidas e com empates. Medir movimentos, espaço adicional, limiar por tamanho e descarte se o comparador falhar. |
| 5 | Concorrência | Medir o caso pronto antes de registrar espera em Channel. Repetir a tentativa após o registro e verificar fechamento, cancelamento e prazo. Mudar o mutex de ConcurrentMap só diante de evidência de contenção ou falta de progresso. |

### P2 iniciado — similaridade de texto

O [benchmark](../../scripts/bench_text_similarity.tn) mantém os controles e acrescenta divergências distribuídas, comprimentos diferentes e outros alfabetos. [Levenshtein](../../crates/runtime-c/src/text_similarity.c) processa blocos de 64 escalares com máscaras de bits. Depois de remover prefixo e sufixo comuns, usa o caminho anterior para menos de 16 escalares no menor texto, mais de 64 símbolos distintos nele ou falha de alocação. O tempo do caminho novo é O(n × ceil(m / 64)) para n ≥ m, com espaço auxiliar linear no menor trecho. A distância irrestrita de Damerau continua independente.

Windows LLVM, `-O2 --no-gc`, seis rodadas alternando os mesmos dois executáveis. Mediana de 42 amostras por entrada e versão, após um aquecimento por rodada. As somas dos resultados coincidiram. Os [testes de referência](../../scripts/test_unicode_text.py) comparam os dois sentidos com programação dinâmica por escalar.

| Levenshtein | Antes (µs) | Depois (µs) | Fator |
| --- | ---: | ---: | ---: |
| ASCII, 2.049 escalares | 4.074,05 | 117,90 | 34,56× |
| Unicode, 2.049 escalares | 4.175,10 | 129,45 | 32,25× |
| 2.049 × 1.025 escalares | 2.007,25 | 61,50 | 32,64× |
| 49 escalares | 2,80 | 0,50 | 5,60× |
| Controle, só o último byte difere | 9,60 | 9,70 | 0,99× |

A variação do controle foi de 0,10 µs. Os demais algoritmos não receberam esta otimização. Manter a conformidade de Unicode, ICU e tzdb. A segmentação regional já permite parada antecipada sobre uma entrada inteira. Entrada por blocos seria outra extensão. Manter os testes de rotação e propagação de observabilidade.

**Em espera por demanda.** Regiões além das sete atuais, agregação concorrente de métricas, rótulos e exportadores, `BinaryHeap`, `StringBuilder` e `ByteBuffer` dedicados, criptografia geral, `BigInt` e `Decimal`. As APIs atuais de construção de texto, buffers e arredondamento permanecem disponíveis.

## Evidência antes das correções (base `2370741e`)

Testes pontuais temporários no Windows com LLVM, usando o executável local de release. A matriz Linux da revisão 130 não foi repetida. Os dois primeiros casos motivaram as mudanças da revisão 131.

| Caso | Resultado |
| --- | --- |
| YAML com `@derive(Json) struct Data { field: f64? }` | Em `-O0` e `-O2`, com e sem GC, `1.25` retornou presente. Cada não finito produziu `{"field":null}` e voltou ausente. `json.encode_with(data, .Reject)` devolveu `NonFinite` nos três casos. |
| CSV com `@derive(Csv) struct Price { price: f64 }` | Nas quatro combinações, codificar uma linha e alimentar o decoder com o resultado rejeitou os três não finitos no registro 2, coluna 1. O controle com `1.25` e o caso separado de string vazia passaram. |
| OrderedMap com valores String | Em 50 inserções na mesma chave seguidas de remoção, 103 alocações e 103 liberações em cada execução sem GC, em `-O0` e `-O2`. |
| Canal com capacidade 1 | Em `-O2 --no-gc`, cancelamento concorrente da recepção vazia e do envio com fila cheia devolveu o valor pendente e preservou o primeiro item. Houve 50 alocações e 50 liberações. O teste não força uma ordem específica de escalonamento. |

## Histórico da revisão 130

### Entregas P1

1. JSON e TOML aceitam atributos nos campos nomeados de variantes. Os [testes de representação](../../crates/driver/tests/serde_representations.tn) cobrem renomeação, alias, defaults, direções, colisões e descarte em falha.
2. Os [erros detalhados](../../crates/driver/tests/serde_precision.tn) mantêm o caminho textual e expõem segmentos Key/Index, comprimento esperado e recebido.
3. Texto inclui os dez protocolos e adaptadores de encoding e os limites de duração.
4. Coleções inclui Deque, crescimento, estresse de índice, descarte de valores e conteúdo de Map/Set independente da ordem de iteração.
5. O pacote de serde reutiliza cinco programas do driver para parsers, posições, limites SIMD/escalares e liberação da arena.

### Entregas e medições P2

- **Texto.** Latin-9 incremental, seis unidades regionais e segmentação por sentença ou palavra com dicionários da ICU. A ausência do provedor é explícita. A comparação binária não reproduz os pesos de colação regionais. Não há justificativa para substituir a ICU silenciosamente.
- **Formatos.** YAML multidocumento e conversões de estruturas com chaves textuais pelo contrato JSON. CSV tipado com escrita e derive de registros planos, incluindo direções independentes. JSON direto com FromTokens e validação completa da gramática antes da projeção. A projeção explícita evita materializar a árvore e percorre a entrada duas vezes.
- **Observabilidade.** A matriz de Linux simula disco cheio e força uma escrita parcial com limite de arquivo. O tracing preserva a decisão de amostragem entre processos com traceparent versão 00. Os consumidores atuais de métricas usam atualização local. Agregação concorrente, rótulos e exportadores dependem de um consumidor com orçamento de cardinalidade e protocolo de saída definidos.
- **Coleções.** Ordenação estável por inserção binária, mapas e conjuntos ordenados em vetor e pontas separadas com espera assíncrona por notificação. As medições ainda não justificam trocar o mutex de ConcurrentMap ou o registro global de espera síncrona.

**Medições locais.** Windows LLVM -O2 sem GC. O [benchmark de similaridade](../../scripts/bench_text_similarity.tn) usa uma rodada de aquecimento e sete amostras. Com 65.537 bytes e diferença no sufixo, as medianas do trigrama foram 4,428 ms para o padrão de 16 letras e 2,502 ms para uma letra repetida. Com 2.049 bytes repetitivos, Levenshtein levou 13,6 µs, Damerau-Levenshtein 13,9 µs e Jaro-Winkler 609,1 µs. Os textos com prefixo comum favorecem as distâncias de edição.

O [benchmark de contenção](../../scripts/bench_collection_tail.tn) executou três rodadas por modo em -O2. Quatro participantes concluíram 2.048 escritas e 6.144 leituras da mesma chave por rodada. A mediana do p99 de escrita foi 100 ns com GC e 200 ns sem GC, valores próximos da resolução do relógio. Para 32 canais independentes com prazo de 5 ms, a mediana do lote foi 14,56 ms com GC e 15,64 ms sem GC, incluindo criação e descarte. Esses resultados não garantem justiça do escalonador.

## Cobertura Linux registrada

Cada programa foi executado em -O0 e -O2, com e sem GC. A imagem-base foi reutilizada e os dois perfis de ICU usaram os mesmos binários.

| Pacote | Execuções aprovadas |
| --- | ---: |
| [Texto e datas](text-linux.md) | 600, sendo 300 por perfil de ICU |
| [Coleções](concurrent-map.md) | 88 |
| [JSON e TOML](serde-backlog.md) | 92 |
| [Dados e observabilidade](data-linux.md) | 60 e 4 testes nativos dos scanners |
| Reverificação de Latin-9, unidades, segmentação e JSON direto | 40, sendo 20 por perfil de ICU |
| Reverificação após unificar o formatador f64 de JSON e CSV | 12 |

O programa [csv_typed](../../crates/driver/tests/csv_typed.tn) importa CSV e JSON na mesma unidade. A regressão cobre as duas direções do derive de CSV e verifica a representação de um campo de ponto flutuante nos dois formatos.

## Base disponível e limites atuais

- **Texto e datas.** As fases [59](phase-59.md), [60](phase-60.md), [61](phase-61.md) e [62](phase-62.md) cobrem escalares, codecs, normalização, grafemas e regex. [`std.date`](phase-58.md) cobre calendário, aritmética, ISO, fusos IANA embarcados e offsets de −23:59 a +23:59. `std.time` cobre relógios e durações. Os geradores de dados Unicode, IANA e regionais estão disponíveis. [Locale](../../crates/resolve/src/std_locale.tn) atende pt-BR, en-US, pt-PT, en-GB, es-ES, de-DE e fr-FR, com parsing regional, tempo relativo, duração, listas e plurais. A colação depende da ICU do sistema.
- **Dados.** [JSON](../../crates/resolve/src/std_json.tn) tem DOM, `JsonDocument` e leitor de tokens. [TOML](../../crates/resolve/src/std_toml.tn) preserva os tipos do formato. Ambos têm conversões explícitas e derive para structs e enums, incluindo genéricos, arrays fixos, mapas e atributos de campos. YAML distingue fluxos de documentos de leitura unitária e rejeita tags explícitas, âncoras e aliases. CSV lê UTF-8 integralmente ou em blocos e oferece conversão explícita por cabeçalho. Por padrão usa vírgula e aceita larguras variáveis. A validação opcional atua na leitura e preserva o cabeçalho. Sem limite configurado, o buffer pode crescer até acomodar o maior registro lógico. CSV aceita derive próprio e YAML usa o contrato JSON. [std.log](../../crates/resolve/src/std_log.tn) inclui emissão estruturada, fila e rotação. [std.tracing](../../crates/resolve/src/std_tracing.tn) propaga contexto explícito, liga spans pai e filho e produz registros para o logger. [std.metrics](../../crates/resolve/src/std_metrics.tn) fornece contador saturante, gauge finito e histograma com limites próprios. As atualizações são locais, sem alocações, e o compartilhamento exige sincronização externa. [std.rand](../../crates/resolve/src/std_rand.tn) fornece geração determinística por semente e bytes do sistema operacional. O [catálogo](../../crates/resolve/src/stdlib.rs) ainda não expõe módulos gerais de criptografia, decimal ou inteiros arbitrários.
- **Coleções.** `Array`, `Map`, `Set` e [`Deque`](../../tests/layers/collections_deque.tn) existem. `String` oferece construção incremental e reaproveitamento com `clear`. `IoByteBuffer` usa `Array<u8>`. Não há tipos públicos separados chamados `StringBuilder` e `ByteBuffer`.
- **Concorrência.** `81aef29f` entregou [Channel](../../manual/09-stdlib.md#bounded-channels) com anel dimensionado na criação, envio recuperável, fechamento, drenagem FIFO, deadline, cancelamento e notificações. A capacidade fica fixa depois da criação. A [espera assíncrona](channel-async.md) passou a separar remetentes e receptores e a repassar sinais abandonados. O [ConcurrentMap](../../manual/09-stdlib.md#partitioned-concurrent-maps) usa mutex por partição e oferece consulta por cópia ou callback síncrono, inserção, atualização atômica e remoção com descarte ou transferência de posse. Consulte as [medições](concurrent-map.md).

## Pendências de documentação e arquitetura

O [plano S2](../plans/self-hosting-s2-s6-subplan.md) e a [Fase 54](../plans/phase-54-fixed-arrays-const-generics.md) ainda registram a realização de `RawColumn` como biblioteca e a migração 54-B2 de `Array`. São trabalhos internos distintos da disponibilidade das coleções.

## Evidências históricas por revisão

### Serialização tipada de JSON e TOML no Linux em 18/12/2026

A [regressão de matrizes genéricas](serde-backlog.md#matrizes-genéricas-e-erros-de-conversores) combina aliases, `flatten` e falhas de conversores. A [matriz Linux](serde-backlog.md) passou nas 72 execuções em QEMU com glibc, incluindo precisão numérica, derives por direção, `flatten`, descarte parcial e balanço de alocações sem GC. O [workflow](../../.github/workflows/serde-linux.yml) também verifica os diagnósticos de direção e de predicados inválidos.

### Coleções e concorrência no Linux em 18/12/2026

A [matriz de coleções](concurrent-map.md) passou nas 64 execuções de cada perfil de duas e quatro vCPUs em glibc. O [workflow](../../.github/workflows/collections-linux.yml) cobre Channel, ConcurrentMap e Array em quatro modos, com cancelamento, contenção e descarte de proprietários. A suíte nativa de Channel verificou também o despertar de remetentes e receptores já bloqueados.

### Matriz de texto, encoding e datas em 18/12/2026

A [matriz Linux](text-linux.md) adicionou os 26 programas pendentes. Passaram 512 execuções em QEMU, 256 por perfil de ICU, nos quatro modos de GC e otimização. O caso de retenção de caracteres conserva a versão original com GC e usa posse explícita sem GC.

### P0 entregue — validação de JSON e TOML com `flatten`

O commit `7a174dee` isolou a [validação do tipo de entrada](../../crates/parser/src/serde/fields.rs) e [cinco regressões](../../crates/driver/tests/serde_flatten_complete.tn). A leitura exige objeto JSON ou tabela TOML antes de decidir se os grupos opcionais estão ausentes, inclusive quando um mapa recolhe as chaves extras. Objetos e tabelas válidos sem esses grupos continuam aceitos.

### P1 entregues

| Área | Commit | Contrato e cobertura |
| --- | --- | --- |
| Serde | `98af3917` | [Precisão e caminhos de erro](../../crates/driver/tests/serde_precision.tn), [conversores e valores padrão](../../crates/driver/tests/serde_hooks.tn) e [representações de enums](../../crates/driver/tests/serde_representations.tn), incluindo ambiguidade e descarte parcial. Mantidas as conversões explícitas e por direção. |
| Texto em Linux | `d1239037` | [Matriz](text-linux.md) com quatro programas de codecs, regex, Unicode, locale, fusos, referências escalares e SSE2, com e sem ICU. O [workflow](../../.github/workflows/text-linux.yml) inclui os arquivos novos. |
| Coleções em Linux | `b26a4bdd` | [ConcurrentMap](concurrent-map.md) com consultas emprestadas e descarte concorrente em glibc e musl, quatro participantes. A [Fase 50](../plans/phase-50-core-standard-library.md) também reconhece a implementação de `Deque` na revisão 121. |
| Array | `f5ef4eac` | [sort_by e binary_search_by](../../crates/driver/tests/array_comparator.tn) aceitam elementos proprietários sem `Comparable`. A busca usa a mesma ordem e retorna a primeira ocorrência ou a posição de inserção. A ordem natural mantém o caminho direto sem criar closures. |
| CSV | `e7f7ab87` | [FromCsv e FromCell](../../crates/driver/tests/csv_typed.tn) convertem registros por cabeçalho. O leitor devolve lotes e distingue coluna ausente, célula vazia e valor inválido. Preserva o limite por registro e a validação de largura. |
| Regex | `203a8676` | [for_each_match e for_each_match_slice](../../tests/text/regex_each.tn) entregam capturas síncronas sem array. A parada antecipada conta a última visita. A varredura preserva offsets UTF-8, avanço após ocorrência vazia e limites. |

### Validação de 17/12/2026

LLVM para Linux x86-64, em QEMU, com e sem GC em `-O0` e `-O2`. Os números abaixo contam as rodadas aprovadas de cada conjunto. A matriz inicial de texto e as tentativas intermediárias de desenvolvimento ficam fora da conta.

| Conjunto | Execuções aprovadas | Verificação |
| --- | ---: | --- |
| P0 isolado | 32 | Oito programas de JSON, TOML e serde, incluindo scanner, arena, datas e os cinco casos de `flatten` |
| Serde integrado | 28 | Precisão, hooks, enums, políticas por direção, opções de campo e duas suítes de `flatten` |
| Texto | 304 | 38 casos por modo e perfil, incluindo os 16 programas de regex. Referências nativas verificadas à parte |
| ConcurrentMap | 48 | Dois programas por modo, três rodadas em cada libc |
| Array | 12 | Ordenação natural, comparador, busca, alocações e ordem de descarte |
| CSV | 16 | Leitura integral, blocos, opções e conversão tipada, incluindo falhas parciais |

Também passaram oito verificações de compilação negativa de Array e 26 testes Rust de parser e resolução. A execução do driver no Windows teve falhas ao abrir alguns binários gerados (erros de sistema 2, 5 e 32). Os casos afetados passaram no Linux. O pacote de texto foi executado em VM local com o executor do repositório. GitHub Actions e Docker ficaram sem execução neste host.

### Validação da estrutura com grupos opcionais

Corrigido em `7a174dee` no [gerador de campos](../../crates/parser/src/serde/fields.rs). A validação do objeto ou tabela ocorre mesmo se todos os grupos opcionais estiverem ausentes. O mapa continua recebendo as chaves extras sob `deny_unknown_fields`. A [regressão](../../crates/driver/tests/serde_flatten_complete.tn) cobre as cinco entradas que eram aceitas em `f1d219b7`.

| Entrada | Resultado após a correção |
| --- | --- |
| JSON `[]` em struct contendo somente grupo opcional | `ExpectedObject` na raiz |
| JSON `{"child":false}` em campo de struct | `ExpectedObject` em `child` |
| TOML `child=42` em campo de struct | `ExpectedTable` em `child` |
| JSON `42` em struct estrita com grupo opcional contendo mapa expandido | `ExpectedObject` na raiz |
| TOML `child=[]` com a mesma struct estrita em `child` | `ExpectedTable` em `child` |

### Resultados locais registrados em 16/12/2026

| Área | Entrega e evidência |
| --- | --- |
| Coleções | [ConcurrentMap](concurrent-map.md) passou em 48 execuções Linux musl e glibc. A consulta preservou o endereço dos valores, houve quatro participantes sob contenção e cada proprietário foi descartado uma vez. |
| Texto | A [matriz Linux](text-linux.md) inclui os codecs da Fase 60, os 15 programas de regex e referências nativas SSE2 e escalares. |
| Dados | Os [caminhos e testes de precisão](../../crates/driver/tests/serde_precision.tn) distinguem chaves literais de caminhos aninhados. `json.encode_with(value, .Reject)` permite rejeitar valores não finitos sem mudar o padrão de `encode`. |
| Dados | [Conversores e defaults](../../crates/driver/tests/serde_hooks.tn) por função e por formato, coleções vazias e [quatro representações de enums](../../crates/driver/tests/serde_representations.tn) com rejeição de ambiguidades sem tag. |

### Flatten integrado na main

| Commit | Entrega | Evidência |
| --- | --- | --- |
| `976b343f` | Expansão de structs locais, aliases e política de campos desconhecidos | [Composição de campos](../../crates/driver/tests/serde_flatten.tn) |
| `b359cec2` | Structs importadas e genéricas, grupos opcionais e mapas de chaves extras | [Tipos e imports](../../crates/driver/tests/serde_flatten_more.tn) |
| `f1d219b7` | Mapas opcionais, validação de colisões dinâmicas no `encode` aninhado e reexportações indiretas | [Composição e descarte](../../crates/driver/tests/serde_flatten_complete.tn) |

### CSV, consultas emprestadas e matrizes Linux integradas na main

| Commit | Entrega | Evidência e limites |
| --- | --- | --- |
| `9d287ad2` | [CSV](../../crates/resolve/src/std_csv.tn) | `max_record_bytes(n)` limita o registro lógico na leitura configurada integral e incremental. O padrão permanece ilimitado. O teste ocorre antes de guardar o byte excedente. [Casos de limites](../../crates/driver/tests/csv_options.tn). |
| `a07997db` | [ConcurrentMap](../../crates/resolve/src/std_concurrent_map.tn) | `inspect` e `inspect_view` permitem consulta sob o lock da partição. `get` continua restrito a valores copiáveis. A [suíte de ownership](../../crates/driver/tests/stdlib_ownership.rs) cobre contenção, descarte, mutação indevida e escape de referências. |
| `23ff2157` | [Texto, locale e fusos em Linux](text-linux.md) | 144 execuções com e sem ICU, nos quatro modos. Em cada perfil, 403.420 comparações de normalização, 853 de grafemas, 1.944 de palavras e 917.546 verificações de offset em 344 fusos. |
| `8f9f48e7` | [YAML, CSV, rand e log em Linux](data-linux.md) | 36 execuções TypedNative e quatro verificações nativas do scanner CSV. O formatador de níveis de log foi corrigido para evitar E1101. |

## Histórico de entregas

- **Serde por direção em `bdc8917a`.** O [gerador](../../crates/parser/src/serde.rs) oferece `ToJson`, `FromJson`, `ToToml` e `FromToml`, limites genéricos por direção, `skip_serializing`, `skip_deserializing` e `skip_serializing_if`. É possível implementar a outra direção manualmente. Os atalhos `Json` e `Toml` continuam disponíveis. Ver [testes de conversão e diagnósticos](../../crates/driver/tests/typed_serde.rs).

- **Sincronização em Linux.** As entregas `1b03b0b6` e `f96f25e1` registram [700 execuções por biblioteca C](concurrent-map.md#validação-de-channel-e-concurrentmap-no-linux) em QEMU x86-64, nas quatro combinações de GC e otimização com musl e glibc 2.39. O teste de chave única confirmou quatro participantes no paralelo e um no serial.
- **Paridade de despacho em `71959fbf`.** A escolha de `TN_PARALLEL_SERIAL=1` acontece no agendamento do intervalo. O callback síncrono de `ConcurrentMap.update` pode ser usado nos dois modos. Armazenar uma closure da região no mapa continua gerando E2101 com posição. Os [testes de paridade](../../crates/driver/tests/parallel_dispatch_parity.rs) compararam 157 arquivos e verificaram o número de participantes.
- A correção do E4720 em `63ae3de6` permite chaves e valores compostos seguros no despacho paralelo normal. As [regressões](../../crates/driver/tests/concurrent_map_compound.tn) passaram nas quatro configurações Windows/LLVM. Os [testes de efeitos](../../crates/driver/tests/stdlib_ownership.rs) preservam a rejeição de I/O e suspensão em hash, igualdade, descarte e atualização.

- **ConcurrentMap em `8750e46f`.** O [mapa particionado](../../crates/resolve/src/std_concurrent_map.tn) oferece `get` para `V.Copyable`, `contains_key`, `insert`, `update`, `remove` e `take`. A última operação devolve a posse do valor. O padrão é 16 partições. Os três testes de integração passaram com e sem GC em `-O0` e `-O2`, além de seis regressões de geração de código em Windows/LLVM. No [benchmark da entrega](concurrent-map.md), com oito workers e 50% de atualizações distribuídas, foram 47,25 milhões de operações/s com GC e 49,59 sem GC. Todas as 3.024 amostras registraram zero alocações no intervalo medido com os mapas preenchidos. Uma única thread e alta concentração numa chave reduzem a vantagem do particionamento.

- **P0 de Shared e closures em `1f0e78c4`.** O compilador reconhece a captura protegida de mapas com alocador padrão. O LLVM pode reservar na pilha os ambientes de closures síncronas que não escapam. O [benchmark atualizado](shared-map-p0.md) registrou zero alocações do TypedNative no intervalo cronometrado em 4.032 amostras.

- **Shared com valores proprietários.** `74df48d8` corrige a transferência de posse na construção e deixa o descarte a cargo do dono final. As [regressões de ownership](../../crates/driver/tests/shared_ownership.tn) passaram para `Map`, `Array` e `String` com `Mutex` e `RwLock`, com e sem GC em `-O0` e `-O2` no Windows/LLVM. Cada execução sem GC registrou 44 alocações e 44 liberações. A [comparação sob contenção](shared-map-benchmark.md) confirmou a importância de eliminar as alocações das closures.

- **CSV incremental.** `5257487c` acrescenta [leitura por blocos](../../crates/resolve/src/std_csv.tn) com `feed` e `finish`, delimitador ASCII configurável na leitura e escrita, cabeçalho obrigatório com nomes únicos e não vazios, largura uniforme ou fixa e erros posicionais entre blocos. A API anterior continua disponível. Na validação da entrega em Windows/LLVM, passaram 12 execuções de CSV e 8 de YAML nas quatro combinações de GC e otimização.

- **Datas e serde.** `19f54704` integra [datas com JSON e TOML](../../manual/09-stdlib.md#dates-in-json-and-toml) por conversões explícitas e derive. `Date` e `DateTime` representam valores locais, `Timestamp` mantém o instante em UTC e `OffsetDateTime` conserva o offset em minutos. O TOML preserva nove dígitos de fração. Construtores diretos de `TomlTime` passam o quinto argumento `submicro_nanos`.

- **Array.** `bb43ff14` entrega `insert`, `remove`, `swap`, `swap_remove`, `truncate`, `reverse`, `sort` e `binary_search` na [Fase 50, §5.5](../plans/phase-50-core-standard-library.md#P50.5.5.1). A [matriz LLVM](../../crates/driver/tests/stdlib_ownership.rs) verifica empréstimos, movimentação de elementos proprietários, descarte e buscas com duplicatas em `-O0` e `-O2`, com e sem GC. O [manual](../../manual/09-stdlib.md#editing-and-ordering-dynamic-arrays) descreve os retornos e a complexidade.

- **Locale.** `4d5e3621` consolidou [sete regiões](../../crates/resolve/src/std_locale.tn) via enum (`PtBR`, `PtPT`, `EnUS`, `EnGB`, `EsES`, `DeDE`, `FrFR`), moeda, percentual, leitura numérica, datas, colação via ICU e [tempo relativo, duração, listas e plurais](../../crates/resolve/src/std_locale_intl.tn). No Windows/LLVM, os [12 testes](../../crates/driver/tests/locale.rs) passaram nas quatro configurações de GC e otimização, além de 44 verificações de datas. A [comparação com Intl](../../scripts/test_locale.cjs) passou nos 3.381 casos por configuração, totalizando 13.524 resultados iguais. A ausência de ICU foi simulada e testada.
- **Empréstimos.** `240eb9e5` corrigiu o lifetime de `String.as_slice()` em cópias e vistas derivadas. A [suíte de ownership](../../crates/driver/tests/stdlib_ownership.rs) inclui os usos válidos após o último acesso, como o autoanexo.

### Texto em 2ad6c9c5

- [Operações de texto](../../crates/resolve/src/std_text_operations.tn) incluem busca literal, substituição, divisão e junção, recorte, preenchimento, inversão por grafemas, caixa Unicode completa, comparação sem distinguir maiúsculas, remoção de acentos e Soundex. Os índices são bytes UTF-8. Os resultados de transformação possuem seus dados.
- `similarity` retorna de 0 a 1 e usa trigramas por padrão. O enum também permite Levenshtein, Damerau-Levenshtein e Jaro-Winkler. Há busca por trechos, palavras inteiras e limiar. A semântica usa os dados Unicode do TypedNative e pode diferir de uma instalação específica de PostgreSQL.
- [Segmentação de palavras](../../crates/resolve/src/std_text_normalization.tn) segue os limites padrão do Unicode 18. O teste de palavras passou para a [suíte de texto](../../crates/driver/tests/text_operations.rs). O [verificador de tipos](../../crates/ty/src/check/extension.rs) resolve argumentos como `.Levenshtein` quando a sobrecarga é determinada e continua rejeitando empates.
- A cópia isolada do commit passou em 20 execuções Windows/LLVM, cinco grupos com e sem GC em `-O0` e `-O2`, três testes de linkedição e uma regressão de sobrecarga. O [teste de conformidade](../../scripts/test_unicode_text.py) passou em 403.420 comparações de normalização, 853 casos de grafemas e 1.944 de palavras.

## Entregas anteriores

| Entrega | Evidência na main |
| --- | --- |
| Empréstimos dos seis iteradores | `a6e1a510` protege `Chars`, `CharIndices`, `MapIter`, `MapKeyIter`, `MapValueIter` e `SetIter`. As [regressões](../../crates/driver/tests/stdlib_ownership.rs) cobrem a invalidação da origem. |
| [Encoding](phase-60.md) | `b38bae7c` integra UTF-16BE, UTF-32, BOM, substituição, ASCII, Latin-1, Windows-1252 e Base64URL aos codecs existentes. |
| [Unicode](phase-61.md) e [regex](phase-62.md) | `8a93357e` entrega NFC, NFD, NFKC, NFKD e grafemas. `e56df0a4` integra compilação, busca, capturas, substituição, split, propriedades Unicode, lookaround, retroreferências e recursão com limites. |
| [YAML](../../crates/resolve/src/std_yaml.tn) e [CSV](../../crates/resolve/src/std_csv.tn) | `e7cec253` e `bb0e7604` entregam leitura, escrita, reutilização de buffer e erros posicionais. A [matriz LLVM](../../crates/driver/tests/yaml_csv.rs) separa os dois formatos e cobre escrita isolada de YAML. |
| [Logging](../../crates/resolve/src/std_log.tn) | `a0670aef` entrega níveis, filtros, campos tipados, texto e JSON Lines, timestamps, memória, stderr, arquivo, writers e destinos compartilhados. [Testes](../../crates/driver/tests/log.rs). |
| [Aleatoriedade](../../crates/resolve/src/std_rand.tn) | `47ec3ebe` entrega SplitMix64 por semente, intervalos e bytes do sistema. `from_system()` semeia o gerador determinístico. `system_fill` acessa a fonte do sistema e limpa a saída em caso de falha. [Testes](../../crates/driver/tests/rand.rs). |
| [Locale](../../crates/resolve/src/std_locale.tn) e [datas](../../crates/resolve/src/std_date.tn) | `0bd5c090` e `9d62b8dd` entregam `locale.format(.PtBR)` e `locale.format(.EnUS)`, números, padrões personalizados, nomes de meses e dias, parsing regional e offsets fixos em horas ou minutos. A [matriz de locale](../../crates/driver/tests/locale.rs) passou nas 20 execuções Windows/LLVM, com mais 16 execuções de regressão de datas. |
