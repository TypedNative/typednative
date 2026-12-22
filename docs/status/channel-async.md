# Channel assíncrono sob contenção

A implementação de [std.sync](../../crates/resolve/src/std_channel.tn)
separa remetentes e receptores. Cada transferência sinaliza o inscrito
mais antigo ainda sem sinal do lado oposto. Fechar acorda as duas filas
inteiras. O sinal indica que vale tentar de novo, sem reservar o item ou a
vaga. A ordem FIFO vale para os valores. Não há garantia de ordem de
conclusão das tarefas.

## Como medir

1. Compilar o [benchmark](../../scripts/bench_collection_tail.tn) em Windows,
   LLVM, `-O2 --no-gc`. Usar `TN_PARALLEL_WORKERS=4` e deixar
   `TN_PARALLEL_SERIAL` ausente. Os participantes do canal são tarefas
   cooperativas. O programa também verifica os quatro workers do mapa.
2. Usar o mesmo fonte do benchmark para a base `188d21b1` e a revisão
   medida. Aquecer cada binário uma vez. Alternar a ordem por cinco
   rodadas e guardar a saída de cada execução em um arquivo UTF-8.
3. Executar `python scripts/summarize_channel_tail.py r1.txt r2.txt r3.txt r4.txt r5.txt`
   por versão. O [resumo](../../scripts/summarize_channel_tail.py) exige
   4.000 operações de cada lado. Na direção medida, 1, 4 ou 32 tarefas
   fazem respectivamente 4.000, 1.000 ou 125 operações cada. Uma tarefa faz
   as 4.000 operações opostas. Cada amostra inclui o `await`. A ordenação
   e impressão ao fim de cada tarefa podem interferir com as demais.

Em cada rodada, calcular a mediana dos percentis das tarefas do lado
medido, o maior p99 e a maior amostra entre elas. Em seguida, calcular
a mediana de cada indicador nas cinco rodadas. Com 125 amostras, o p99
é o segundo maior valor. Uma tarefa que demora para começar pode ter um
p99 baixo mesmo tendo esperado quase todo o lote.

## Latência por operação

Tempos em µs, sem instrumentação. A coluna intermediária usa filas
separadas e sinalização seletiva, ainda com uma espera do sistema por
inscrição. A última versão também adia essa espera.

| Vagas | Tarefas | Operação | p99 base | p99 seletivo | p50 final | p95 final | p99 final | Maior p99 final | Máximo base | Máximo final |
| ---: | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1 | envio | 41,10 | 44,30 | 1,00 | 1,50 | 1,60 | 1,60 | 95,30 | 7,30 |
| 1 | 1 | recepção | 41,30 | 43,60 | 0,90 | 1,00 | 1,00 | 1,00 | 199,20 | 83,30 |
| 1 | 4 | envio | 109,65 | 163,65 | 4,40 | 4,50 | 4,60 | 4,70 | 74665,60 | 42,80 |
| 1 | 4 | recepção | 107,00 | 167,35 | 4,40 | 4,50 | 4,60 | 4,60 | 75452,30 | 125,30 |
| 1 | 32 | envio | 594,15 | 2484,15 | 79,90 | 84,00 | 99,85 | 104,50 | 896161,00 | 159,80 |
| 1 | 32 | recepção | 533,75 | 2496,90 | 80,10 | 84,10 | 94,05 | 95,30 | 896023,60 | 354,00 |
| 64 | 1 | envio | 19,30 | 19,40 | 0,10 | 0,20 | 10,90 | 10,90 | 31,70 | 19,50 |
| 64 | 1 | recepção | 19,50 | 19,60 | 0,10 | 0,20 | 10,80 | 10,80 | 86,10 | 71,20 |
| 64 | 4 | envio | 73,05 | 72,15 | 0,10 | 0,20 | 32,90 | 33,80 | 1521,70 | 711,10 |
| 64 | 4 | recepção | 72,15 | 73,10 | 0,10 | 0,20 | 32,85 | 33,80 | 1586,50 | 732,40 |
| 64 | 32 | envio | 331,95 | 329,65 | 0,10 | 0,20 | 58,85 | 623,20 | 15821,40 | 3400,80 |
| 64 | 32 | recepção | 365,75 | 360,90 | 0,10 | 0,20 | 53,80 | 107,10 | 14295,50 | 1982,00 |

Com quatro tarefas e um espaço, os [135 e 144 µs históricos](stdlib-integration.md#coleções-e-formatos)
caíram para 4,60 µs nos dois sentidos (−96,6% e −96,8%). Frente à base
remedida, as reduções foram de 95,8% e 95,7%. A seleção sozinha reduziu
os máximos, mas piorou o p99 nessa configuração. Distribuir a vez entre
os participantes também distribuiu o custo de armar a espera. Com 32
tarefas e 64 vagas ainda há dispersão entre participantes.

No [controle com fila pronta](../../scripts/bench_stdlib_p2.tn), cinco
argumentos auxiliares, 20 mil pares levaram 5,61 ms na mediana de sete
execuções, igual à referência arredondada. Para 32 canais ociosos com
prazo de 5 ms, as cinco rodadas deram 8,27 e 16,33 ms por lote. Em 25
pares adicionais alternados com intervalo aleatório, as medianas foram
11,68 e 10,72 ms e os p95 foram 20,39 e 18,68 ms. Esse controle inclui
criação e descarte. Não há ganho consistente demonstrado no caso ocioso.

## Origem do custo

Uma execução diagnóstica separada por versão, com capacidade 1, somou os
dois lados do canal. Contadores temporários em uma cópia de teste
marcaram a inscrição, o primeiro sinal, a saída da espera e a primeira
tentativa após o despertar. A segunda duração inclui o processamento da
retomada até a saída da espera. O relógio e a verificação de falhas de
teste encarecem essas medições. Não somar as médias ao p99 da tabela
anterior.

| Tarefas | Operação | Versão | Inscrições | Tentativas de sinal | Voltaram a esperar | Inscrição até sinal (µs) | Sinal até saída (µs) | CPU do processo (ms) | Alocações TN |
| ---: | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | envio | base | 7998 | 7998 | 0 | 15,09 | 18,86 | 156,25 | 48008 |
| 1 | envio | final | 7998 | 7998 | 0 | 8,40 | 10,69 | 93,75 | 48008 |
| 1 | recepção | base | 7999 | 7999 | 0 | 15,10 | 18,84 | 171,88 | 48011 |
| 1 | recepção | final | 7999 | 7999 | 0 | 8,38 | 10,61 | 78,12 | 48011 |
| 4 | envio | base | 15993 | 23988 | 7995 | 42,30 | 53,66 | 375,00 | 72005 |
| 4 | envio | final | 7998 | 7998 | 0 | 66,72 | 17,23 | 140,62 | 48020 |
| 4 | recepção | base | 15997 | 23995 | 7998 | 42,19 | 53,53 | 437,50 | 72017 |
| 4 | recepção | final | 7999 | 7999 | 0 | 65,08 | 16,82 | 140,62 | 48023 |
| 32 | envio | base | 71951 | 135904 | 63953 | 1021,75 | 687,32 | 5281,25 | 239991 |
| 32 | envio | final | 7998 | 7998 | 0 | 2391,42 | 74,80 | 593,75 | 48132 |
| 32 | recepção | base | 71983 | 135967 | 63984 | 1067,23 | 716,11 | 5328,12 | 240087 |
| 32 | recepção | final | 7999 | 7999 | 0 | 2390,36 | 74,76 | 593,75 | 48135 |

Cada inscrição recebeu um primeiro sinal. As tentativas adicionais
atingiam inscritos já sinalizados. Com uma vaga, o aumento do tempo
médio até o sinal na versão final acompanha a eliminação das reinscrições.
Com 64 vagas e 32 tarefas várias vagas podem aparecer antes da próxima
retomada. As tentativas de sinal caíram de 132.192 para 1.101 no envio
e de 136.192 para 1.133 na recepção, mas as reinscrições continuaram em
946 e 977. O tempo de CPU vem de `GetProcessTimes` e as alocações de
`core.mem.alloc_count`, que não conta cada alocação nativa ou handle.

## Garantias e testes

- A [fila](../../crates/runtime-c/src/pool_wait.c) retira o inscrito e
  repassa um sinal abandonado sob o mesmo mutex. O canal verifica o token e
  o prazo absoluto antes de tentar, depois de se inscrever e ao retomar.
  Uma falha de envio devolve o valor. HTTP e log continuam notificando
  todos os inscritos.
- O [executor](../../crates/runtime-c/src/async_io.c) consulta o sinal em
  memória quando só há esperas desse tipo e há trabalho disponível.
  Antes de bloquear ou ao combinar com outro I/O, publica o evento ou
  descritor e verifica o sinal para cobrir a corrida com outra thread.
- [Testes TypedNative](../../crates/driver/tests/channel_async.tn) cobrem
  cancelamento após seleção, fila cheia e vazia, fechamento com oito
  tarefas por direção, drenagem e descarte. Os [testes nativos](../../crates/runtime-c/tests/async_events.c)
  cobrem ordem, expiração, abandono, fila mista e sinal de outra thread.
- Windows e Linux x86-64 via QEMU com glibc 2.39, com e sem GC em
  `-O0` e `-O2`. Os sete testes de Channel em `stdlib_ownership` e o
  recorte de Channel da [matriz Linux](../../scripts/map_linux/run.sh)
  exercitaram 44 casos em cada sistema, incluindo as três falhas injetadas.
  O teste nativo de eventos passou nos quatro modos nos dois sistemas.
- No Windows, passaram também os testes nativos de Channel e do executor,
  os sete testes de `log` e o cliente HTTP em loopback. Os casos de log e
  HTTP que usam a fila compartilhada rodaram com e sem GC em ambos os
  níveis de otimização. A compilação e os testes usaram uma cópia isolada
  de `188d21b1` com as mudanças de Channel. O `cargo check --locked
  --workspace --all-targets` passou no checkout de trabalho.
