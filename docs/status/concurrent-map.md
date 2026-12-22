# ConcurrentMap sob contenção

## Revisão 130 em 18/12/2026

A matriz com quatro vCPUs passou em 88 execuções. Os casos adicionais cobrem endpoints assíncronos, coleções ordenadas, Deque e validação de Map/Set independente da ordem. Consulte as [medições de contenção](stdlib-backlog.md) para o teste de chave única.


O `std.sync.ConcurrentMap` com 16 partições atingiu **47,25 milhões de operações/s com GC e 49,59 sem GC** com oito workers e 50% de atualizações em chaves distribuídas. O ganho frente à melhor política de `Shared<Map>` com um lock foi de 6,55× e 7,21× na mesma rodada. Frente ao melhor protótipo manual de 16 partições, o ganho foi de 41% e 45%.

O protótipo distribui chaves inteiras pelo resto da divisão e escolhe um dos mapas com uma sequência de desvios. O mapa novo calcula a partição a partir do hash e atualiza o valor no lugar com uma única busca sob o mutex. O protótipo faz `get` e `insert` sob o mesmo lock. A comparação inclui os custos dessas APIs e formas de roteamento.

## Quando usar

- Com chaves distribuídas e 50% de atualizações, 16 partições superaram o melhor lock único a partir de dois workers nesta máquina.
- Com um worker, um único `Shared<Map, Mutex>` chegou a 72,88 e 74,68 milhões de operações/s. O `ConcurrentMap` padrão chegou a 46,51 e 46,18. Uma partição reduziu a diferença.
- Com 90% dos acessos na mesma chave os resultados variaram. Com oito workers e só 10% de atualizações, o mapa padrão sem GC ficou em 11,11 contra 14,74 milhões de operações/s de um único `RwLock`. Nesse perfil, compare com menos partições.
- As 3.024 amostras registraram zero alocações e liberações do TypedNative no intervalo cronometrado. As chaves já existiam. Inserir chaves novas, crescer, construir ou destruir um mapa tem custos separados.

## Matriz Linux de coleções em 18/12/2026

O [workflow](../../.github/workflows/collections-linux.yml) roda sob demanda e nos pull requests que alteram os arquivos monitorados. Ele testa os bloqueios de Channel com Clang e depois executa os programas TypedNative com LLVM. Para reproduzir em Linux x86-64 com Clang, Python 3.10 ou mais recente e o toolchain Rust do projeto, escolha um diretório de saída novo.

```sh
set -eu
ulimit -c 0
clang --version
cargo test --locked -p runtime-c --test channel -- --nocapture
cargo build --locked -p driver --bin tn
python3 scripts/test_map_linux.py --out target/collections-linux
sh target/collections-linux/run.sh
```

O [preparador](../../scripts/test_map_linux.py) mantém o nome anterior e agora compila 16 programas em `-O0` e `-O2`, com e sem GC. O [executor](../../scripts/map_linux/run.sh) solicita quatro workers, desativa o despacho serial forçado, usa `TN_GC_THRESHOLD=1` e limita cada processo a 120 segundos. Por padrão o teste de contenção requer quatro participantes. Em máquinas menores use `--min-workers 2`, como na CI. O teste ainda exige a participação de todos os workers concedidos pelo runtime em cada rodada. Um único participante sempre falha.

| Grupo | Programas | O que se verifica |
| --- | ---: | --- |
| Channel | 7 | Anel, FIFO, fechamento, drenagem, opcionais aninhados, recuperação do envio, timeout, cancelamento e descarte de itens pendentes |
| ConcurrentMap | 6 | Colisões, chaves compostas, atualizações concorrentes, consulta sem cópia, transferência e descarte sob contenção |
| Array | 3 | Edições, busca, ordenação por comparador, conteúdo dos elementos e ordem de descarte |

Dez programas imprimem contadores de memória. Neles, o executor exige alocações positivas, zero liberações explícitas com GC e equilíbrio entre alocações e liberações sem GC. A sequência dos eventos de descarte também é conferida. O [mapa sob contenção](../../crates/driver/tests/concurrent_map_contention.tn) verifica individualmente 768 proprietários em oito rodadas.

A [suíte nativa](../../crates/runtime-c/tests/channel.rs) exercita dois produtores e dois consumidores num anel de quatro posições. A prova de cancelamento aguarda o registro do remetente ou receptor antes de sinalizar, fechar o canal ou liberar a operação. Ela também verifica se restaram esperas registradas. O [teste TypedNative](../../crates/driver/tests/channel_wait.tn) cobre o token previamente cancelado, o prazo expirado e a recuperação do valor.

### Rodada local

Na base `dca984a8` com a matriz ampliada, os executáveis LLVM foram compilados no Windows para Linux x86-64 e rodaram em QEMU, Ubuntu 24.04.5, glibc 2.39. Para repetir o pacote TypedNative em uma instalação local do QEMU já preparada, gere-o com `--target-triple x86_64-unknown-linux-gnu` e o Clang de compilação cruzada. Execute `python3 scripts/qemu_linux.py target/collections-linux`. Os filtros `--opt O0` e `--opt O2` reutilizam o pacote.

| vCPUs | -O0 GC | -O0 sem GC | -O2 GC | -O2 sem GC | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4 | 16/16 | 16/16 | 16/16 | 16/16 | 64/64 |
| 2 | 16/16 | 16/16 | 16/16 | 16/16 | 64/64 |

Os mesmos binários foram usados nos dois perfis, exceto o teste de contenção que incorpora o mínimo de participantes. Três controles negativos confirmaram a rejeição de contadores inválidos, desequilíbrio sem GC e eventos divergentes.

Em uma execução separada, os drivers C da suíte nativa foram compilados para o convidado usando o runtime da revisão base. Houve 14 saídas normais, incluindo duas repetições com coleta forçada, e 12 abortos esperados com status 134 e diagnóstico conferido por envio após fechamento ou capacidade inválida. O workflow hospedado não foi executado nesta rodada.

## Histórico de consultas emprestadas e descarte concorrente

Em 16/12/2026 e novamente em 17/12/2026, foram três rodadas de oito execuções por biblioteca em QEMU x86-64 com quatro vCPUs, Linux 6.18.60 e binários LLVM gerados no Windows. Os executáveis musl tiveram linkedição estática e rodaram em Alpine. Os de glibc tiveram linkedição dinâmica e rodaram em Ubuntu 24.04.5 com glibc 2.39.

| Biblioteca | Consulta sem cópia | Descarte sob contenção | Falhas |
| --- | ---: | ---: | ---: |
| musl | 12/12 | 12/12 | 0 |
| glibc | 12/12 | 12/12 | 0 |

O [teste de consulta](../../crates/driver/tests/concurrent_map_inspect.tn) compara os endereços dos dados e do slot e confere o contador de alocações. O [teste de contenção](../../crates/driver/tests/concurrent_map_contention.tn) exige os quatro participantes em cada rodada e confere oito séries de 768 proprietários por execução. Cada identificador precisa de exatamente um descarte. Todas as execuções sem GC tiveram balanço entre alocações e liberações.

## Validação de Channel e ConcurrentMap no Linux

Em 15/12/2026, a mesma matriz passou com **musl e glibc** em Linux x86-64. Foram 700 execuções por biblioteca, em QEMU com quatro vCPUs e kernel Linux 6.18.60 do Alpine. Os binários TypedNative foram gerados no Windows com o backend LLVM. Zig/Clang compilou os drivers C e fez a linkedição. A VM executou os programas e os drivers. As medições de desempenho acima são de outra rodada.

| Ambiente da VM | Base dos testes | Linkedição | Saídas normais | Abortos esperados | Falhas inesperadas |
| --- | --- | --- | ---: | ---: | ---: |
| Alpine com musl | `71959fbf` com as regressões de `1b03b0b6` | Estática | 640 | 60 | 0 |
| Ubuntu 24.04.5 LTS com glibc 2.39 | `1b03b0b6` | Dinâmica | 640 | 60 | 0 |

Na rodada Ubuntu, `llvm-readelf -l -d` confirmou o interpretador `/lib64/ld-linux-x86-64.so.2` e a dependência de `libc.so.6` nos 76 executáveis. Dentro da VM, o carregador com `--list` resolveu todos para `/lib/x86_64-linux-gnu/libc.so.6`. A própria biblioteca informou a versão `2.39-0ubuntu8.8`. O teste de chave única chegou a 1.000 atualizações nas 60 execuções com quatro participantes e nas 60 com despacho serial forçado.

### Resultados por biblioteca C

| Configuração | 19 cenários × 5 rodadas | 8 cenários × 10 rodadas | Total |
| --- | ---: | ---: | ---: |
| GC, `-O0` | 95 | 80 | 175 |
| GC, `-O2` | 95 | 80 | 175 |
| Sem GC, `-O0` | 95 | 80 | 175 |
| Sem GC, `-O2` | 95 | 80 | 175 |

Em cada ambiente, na primeira série, `TN_GC_THRESHOLD=1` forçou coletas nos programas com GC. Houve 60 abortos esperados por envio após fechamento ou capacidade inválida. Cada um exigiu a mensagem correspondente e o código de saída 134. A segunda série repetiu os casos de contenção, fechamento, notificações, timeout e despacho com o limiar padrão. O limite externo foi de 30 segundos por processo.

- **Channel.** Dois produtores e dois consumidores transferiram 1.000 valores distintos por execução num anel de quatro posições. O teste verifica cada valor, a soma e a contagem. Também houve cobertura de cancelamento, drenagem, recuperação do valor não enviado e descarte.
- **ConcurrentMap.** Com `TN_PARALLEL_WORKERS=4`, o teste de chave única registrou quatro participantes no paralelo e um no serial forçado. Ambos chegaram a 1.000 atualizações. Os demais testes cobriram crescimento, colisões, tipos compostos e remoção. O teste com valores proprietários e descarte explícito é sequencial.

### Suítes de regressão em Linux

Com Clang disponível, execute os comandos abaixo na raiz do projeto. Eles rodam as suítes de regressão uma vez. As repetições da matriz acima foram feitas com os executáveis individuais. Confira se os testes nativos não indicam `skipping` no log.

```sh
clang --version &&
cargo test -p runtime-c --test channel -- --nocapture &&
cargo test -p driver --test stdlib_ownership -- channel concurrent_map --nocapture &&
cargo test -p driver --test parallel_dispatch_parity forced_serial -- --nocapture
```

## Reprodução

Windows x64, LLVM `-O2`, base `1f0e78c4` mais as alterações do mapa. O [script](../../scripts/bench_shared_map.py) alterna aleatoriamente os executáveis com semente fixa, confere o número de threads pelo identificador do sistema e valida quantidade de chaves, soma e soma ponderada por grupo de chaves. Cada processo faz um aquecimento e seis cargas com 8.192 chaves e 131.072 operações por carga. O relógio inclui o despacho e a junção das oito tarefas. A inicialização e a validação ficam fora do intervalo.

```powershell
py -3 scripts/bench_shared_map.py --tn target/debug/tn.exe --out target/cm-bench-final --mode compare --repeats 7
```

A primeira rodada mediu 47,58 e 47,64 milhões de operações/s no cenário 50/50 distribuído com oito workers. Repetimos a matriz após remover a anotação LLVM `nosync` da declaração de `tn_parallel_for`. A tabela usa a rodada final. Cada linha apresenta medianas de sete amostras em milhões de operações por segundo. M1 e R1 representam `Shared` com um mutex ou um RwLock. P16 é o melhor dos dois protótipos manuais com 16 partições. C1, C4 e C16 indicam as partições de `ConcurrentMap`. As razões comparam C16 com o melhor lock único e com P16 na mesma rodada. A última coluna traz o melhor P16 do [levantamento anterior](shared-map-p0.md).

| GC | Workers | Atualizações | Chave quente | M1 | R1 | P16 | C1 | C4 | C16 | C16/lock | C16/P16 | P16 anterior |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Sim | 1 | 0% | — | 123,65 | 116,01 | 21,95 | 76,96 | 55,00 | 50,03 | 0,40 | 2,28 | 21,06 |
| Sim | 1 | 10% | — | 100,32 | 97,13 | 20,36 | 72,46 | 53,20 | 48,07 | 0,48 | 2,36 | 19,49 |
| Sim | 1 | 50% | — | 72,88 | 70,11 | 15,86 | 69,56 | 50,95 | 46,51 | 0,64 | 2,93 | 15,09 |
| Sim | 1 | 100% | — | 52,57 | 51,79 | 13,01 | 74,99 | 55,06 | 50,05 | 0,95 | 3,85 | 12,44 |
| Sim | 1 | 10% | 90% | 94,51 | 89,12 | 64,13 | 74,86 | 72,10 | 70,75 | 0,75 | 1,10 | 64,67 |
| Sim | 1 | 50% | 90% | 72,91 | 69,80 | 49,26 | 75,68 | 72,84 | 71,67 | 0,98 | 1,46 | 48,42 |
| Sim | 2 | 0% | — | 31,37 | 36,61 | 28,80 | 37,69 | 37,38 | 55,12 | 1,51 | 1,91 | 29,66 |
| Sim | 2 | 10% | — | 26,82 | 28,77 | 25,88 | 34,41 | 38,82 | 50,42 | 1,75 | 1,95 | 28,46 |
| Sim | 2 | 50% | — | 19,97 | 19,13 | 20,90 | 30,38 | 30,69 | 43,24 | 2,16 | 2,07 | 20,82 |
| Sim | 2 | 100% | — | 18,05 | 16,93 | 17,15 | 32,44 | 31,78 | 42,86 | 2,37 | 2,50 | 17,37 |
| Sim | 2 | 10% | 90% | 27,68 | 28,97 | 31,48 | 33,02 | 31,77 | 36,21 | 1,25 | 1,15 | 33,66 |
| Sim | 2 | 50% | 90% | 21,05 | 21,10 | 25,31 | 29,24 | 31,22 | 24,88 | 1,18 | 0,98 | 24,65 |
| Sim | 4 | 0% | — | 24,19 | 49,33 | 39,60 | 15,52 | 26,30 | 58,32 | 1,18 | 1,47 | 39,58 |
| Sim | 4 | 10% | — | 18,74 | 23,27 | 36,71 | 22,21 | 30,76 | 54,22 | 2,33 | 1,48 | 36,96 |
| Sim | 4 | 50% | — | 13,88 | 12,34 | 28,83 | 19,69 | 24,83 | 46,47 | 3,35 | 1,61 | 28,63 |
| Sim | 4 | 100% | — | 12,07 | 11,49 | 23,52 | 21,44 | 22,85 | 46,67 | 3,87 | 1,98 | 23,11 |
| Sim | 4 | 10% | 90% | 18,38 | 22,28 | 22,04 | 23,32 | 19,24 | 24,48 | 1,10 | 1,11 | 24,13 |
| Sim | 4 | 50% | 90% | 15,63 | 13,40 | 13,15 | 20,27 | 21,27 | 14,85 | 0,95 | 1,13 | 14,53 |
| Sim | 8 | 0% | — | 22,05 | 39,74 | 43,45 | 10,79 | 15,38 | 56,72 | 1,43 | 1,31 | 42,72 |
| Sim | 8 | 10% | — | 10,54 | 14,56 | 41,34 | 12,73 | 24,87 | 54,54 | 3,75 | 1,32 | 40,24 |
| Sim | 8 | 50% | — | 7,22 | 6,03 | 33,47 | 11,76 | 20,29 | 47,25 | 6,55 | 1,41 | 32,30 |
| Sim | 8 | 100% | — | 6,79 | 5,60 | 27,01 | 11,70 | 12,78 | 44,69 | 6,58 | 1,65 | 26,06 |
| Sim | 8 | 10% | 90% | 11,54 | 13,67 | 14,09 | 14,38 | 11,87 | 15,37 | 1,12 | 1,09 | 15,39 |
| Sim | 8 | 50% | 90% | 8,32 | 7,22 | 8,78 | 12,48 | 13,11 | 9,46 | 1,14 | 1,08 | 8,77 |
| Não | 1 | 0% | — | 130,47 | 123,39 | 22,30 | 77,90 | 55,04 | 49,34 | 0,38 | 2,21 | 22,15 |
| Não | 1 | 10% | — | 104,87 | 100,28 | 20,54 | 72,57 | 52,95 | 47,78 | 0,46 | 2,33 | 20,47 |
| Não | 1 | 50% | — | 74,68 | 71,95 | 15,71 | 69,98 | 50,77 | 46,18 | 0,62 | 2,94 | 15,25 |
| Não | 1 | 100% | — | 53,99 | 54,09 | 12,91 | 75,00 | 55,26 | 50,42 | 0,93 | 3,90 | 12,35 |
| Não | 1 | 10% | 90% | 94,99 | 91,48 | 67,30 | 76,03 | 72,53 | 72,20 | 0,76 | 1,07 | 66,27 |
| Não | 1 | 50% | 90% | 74,31 | 71,88 | 50,85 | 76,66 | 73,51 | 72,84 | 0,98 | 1,43 | 50,00 |
| Não | 2 | 0% | — | 28,93 | 33,17 | 28,49 | 26,78 | 37,80 | 55,53 | 1,67 | 1,95 | 28,72 |
| Não | 2 | 10% | — | 27,35 | 27,31 | 26,51 | 28,57 | 35,29 | 50,66 | 1,85 | 1,91 | 25,90 |
| Não | 2 | 50% | — | 19,67 | 18,98 | 20,74 | 21,23 | 30,78 | 43,11 | 2,19 | 2,08 | 20,36 |
| Não | 2 | 100% | — | 17,84 | 17,61 | 16,59 | 24,63 | 29,62 | 42,53 | 2,38 | 2,56 | 16,77 |
| Não | 2 | 10% | 90% | 24,78 | 29,12 | 33,92 | 30,62 | 29,59 | 30,63 | 1,05 | 0,90 | 31,86 |
| Não | 2 | 50% | 90% | 22,46 | 22,12 | 23,26 | 23,33 | 24,42 | 24,93 | 1,11 | 1,07 | 22,70 |
| Não | 4 | 0% | — | 20,20 | 35,80 | 39,79 | 17,10 | 28,04 | 57,86 | 1,62 | 1,45 | 39,25 |
| Não | 4 | 10% | — | 18,69 | 21,90 | 36,03 | 14,92 | 27,28 | 54,42 | 2,48 | 1,51 | 36,35 |
| Não | 4 | 50% | — | 11,82 | 11,01 | 28,56 | 14,51 | 24,65 | 47,32 | 4,00 | 1,66 | 28,21 |
| Não | 4 | 100% | — | 9,57 | 9,00 | 23,69 | 14,20 | 23,76 | 45,46 | 4,75 | 1,92 | 23,64 |
| Não | 4 | 10% | 90% | 16,37 | 21,75 | 25,41 | 17,05 | 18,28 | 18,46 | 0,85 | 0,73 | 23,78 |
| Não | 4 | 50% | 90% | 12,98 | 12,03 | 13,82 | 13,69 | 15,03 | 14,76 | 1,14 | 1,07 | 14,15 |
| Não | 8 | 0% | — | 23,82 | 47,60 | 44,13 | 13,12 | 20,36 | 56,26 | 1,18 | 1,27 | 43,32 |
| Não | 8 | 10% | — | 9,78 | 15,56 | 42,16 | 9,12 | 19,79 | 53,29 | 3,42 | 1,26 | 40,81 |
| Não | 8 | 50% | — | 6,50 | 6,88 | 34,15 | 7,51 | 19,71 | 49,59 | 7,21 | 1,45 | 32,61 |
| Não | 8 | 100% | — | 5,95 | 7,32 | 27,41 | 7,30 | 18,95 | 47,56 | 6,50 | 1,74 | 26,02 |
| Não | 8 | 10% | 90% | 13,83 | 14,74 | 13,15 | 9,70 | 10,90 | 11,11 | 0,75 | 0,85 | 15,39 |
| Não | 8 | 50% | 90% | 6,23 | 7,34 | 7,78 | 8,95 | 9,11 | 9,20 | 1,25 | 1,18 | 8,00 |
