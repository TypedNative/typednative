# Shared e ambientes de closures no LLVM

## Atualização após os dois P0

Medição com as alterações locais sobre `74df48d8`, no mesmo Windows x64, Ryzen 7 7800X3D e LLVM `-O2` do [levantamento original](shared-map-benchmark.md). O [script atualizado](../../scripts/bench_shared_map.py) manteve as 8.192 chaves, oito tarefas, cargas, verificações, aquecimento e sete repetições. As partições são agora variáveis locais `Shared<Map<i32, i32>, Policy>`, sem o wrapper `@thread_safe`. Essa mudança de representação também pode influenciar o tempo. A execução valida a quantidade de threads e três somas por partição, incluindo a contagem de entradas.

### Efeito de cada mudança

1. O compilador passou a aceitar a captura por referência do mapa protegido. A prova usa a origem local em `Map.new` ou `Map.with_capacity`, a compatibilidade dos argumentos com threads e os acessos por `read` e `write`. Uma rodada intermediária de verificação com duas repetições, um lock, oito threads e 50% de atualizações ainda registrou 131.073 alocações em 131.072 operações. A melhor mediana foi de 2,41 milhões de operações/s com GC e 5,40 sem GC. Antes, com o wrapper de medição, os resultados correspondentes eram 2,44 e 5,61.
2. O LLVM passou a reservar o ambiente da closure na entrada da função quando comprova uso síncrono, incluindo a junção do `parallel for`. Em 2.016 amostras com captura por operação a contagem caiu de 131.073 para zero. Nas outras 2.016, com callbacks reutilizados, caiu de 17 para zero. São contagens de `core.mem.alloc_count()` no intervalo medido. O custo da preparação, alocações próprias do sistema e crescimento do mapa ficam fora dessa comparação.
3. Com 16 partições e oito threads em 50/50, a versão comum agora chega a 32,30 milhões de operações/s com GC e 32,61 sem GC. A versão manual com reutilização chegou respectivamente a 34,44 e 32,97. O uso comum dispensa o endereço local do controle experimental.

### Decisão

Manter o mapa com um único lock para o caso geral. Avaliar o mapa particionado para 4 ou mais threads com atualizações distribuídas. Em 50/50 com oito threads, 16 partições superaram a melhor política de lock único em 3,87× com GC e 4,36× sem GC. Com 90% das operações numa mesma chave a taxa caiu para 0,83× e 0,85×. Em leitura pura com oito threads, um único `RwLock` foi mais rápido que o protótipo particionado.

Os mapas tinham capacidade para a carga e recebiam atualizações de chaves existentes. Estes dados não cobrem latência de cauda, crescimento, remoção nem progresso dos escritores. A frequência das coletas e o custo da pilha também não foram medidos isoladamente.

### Medianas com captura por operação

Milhões de operações por segundo. Para cada topologia, “antes” usa a melhor política original. As outras duas colunas mostram as políticas atuais. “Ganho” compara a melhor mediana atual com a melhor anterior da mesma linha, antes do arredondamento.

#### Com GC

| Threads | Leitura/escrita | Distribuição | Partições | Antes | Mutex | RwLock | Ganho |
|---:|---:|---|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 1 | 10,19 | 121,53 | 116,19 | 11,93× |
| 1 | 100/0 | distribuídas | 4 | 8,12 | 34,45 | 32,60 | 4,24× |
| 1 | 100/0 | distribuídas | 16 | 6,80 | 21,06 | 19,94 | 3,10× |
| 1 | 90/10 | distribuídas | 1 | 8,20 | 97,81 | 94,58 | 11,93× |
| 1 | 90/10 | distribuídas | 4 | 5,10 | 32,40 | 30,84 | 6,35× |
| 1 | 90/10 | distribuídas | 16 | 4,57 | 19,49 | 18,64 | 4,27× |
| 1 | 50/50 | distribuídas | 1 | 7,45 | 71,66 | 69,04 | 9,62× |
| 1 | 50/50 | distribuídas | 4 | 7,61 | 27,55 | 25,76 | 3,62× |
| 1 | 50/50 | distribuídas | 16 | 6,04 | 15,09 | 14,51 | 2,50× |
| 1 | 0/100 | distribuídas | 1 | 12,83 | 51,40 | 51,06 | 4,01× |
| 1 | 0/100 | distribuídas | 4 | 5,19 | 24,28 | 24,35 | 4,69× |
| 1 | 0/100 | distribuídas | 16 | 4,12 | 12,44 | 11,86 | 3,02× |
| 1 | 90/10 | 90% na mesma chave | 1 | 9,01 | 90,90 | 88,57 | 10,09× |
| 1 | 90/10 | 90% na mesma chave | 4 | 10,18 | 74,67 | 72,50 | 7,33× |
| 1 | 90/10 | 90% na mesma chave | 16 | 9,72 | 64,67 | 61,22 | 6,65× |
| 1 | 50/50 | 90% na mesma chave | 1 | 7,03 | 70,52 | 69,51 | 10,03× |
| 1 | 50/50 | 90% na mesma chave | 4 | 6,38 | 59,05 | 56,65 | 9,26× |
| 1 | 50/50 | 90% na mesma chave | 16 | 5,98 | 48,42 | 47,35 | 8,10× |
| 2 | 100/0 | distribuídas | 1 | 5,62 | 34,86 | 48,41 | 8,62× |
| 2 | 100/0 | distribuídas | 4 | 5,38 | 28,15 | 29,08 | 5,41× |
| 2 | 100/0 | distribuídas | 16 | 4,89 | 29,66 | 28,46 | 6,06× |
| 2 | 90/10 | distribuídas | 1 | 4,69 | 24,81 | 31,19 | 6,66× |
| 2 | 90/10 | distribuídas | 4 | 4,04 | 26,00 | 27,53 | 6,82× |
| 2 | 90/10 | distribuídas | 16 | 3,71 | 28,46 | 25,15 | 7,66× |
| 2 | 50/50 | distribuídas | 1 | 4,31 | 20,21 | 20,19 | 4,69× |
| 2 | 50/50 | distribuídas | 4 | 5,35 | 21,26 | 21,46 | 4,01× |
| 2 | 50/50 | distribuídas | 16 | 4,83 | 20,82 | 20,18 | 4,31× |
| 2 | 0/100 | distribuídas | 1 | 5,96 | 16,87 | 19,67 | 3,30× |
| 2 | 0/100 | distribuídas | 4 | 4,09 | 18,65 | 19,40 | 4,74× |
| 2 | 0/100 | distribuídas | 16 | 3,51 | 17,37 | 16,34 | 4,95× |
| 2 | 90/10 | 90% na mesma chave | 1 | 5,16 | 27,26 | 30,03 | 5,82× |
| 2 | 90/10 | 90% na mesma chave | 4 | 5,78 | 28,52 | 31,01 | 5,36× |
| 2 | 90/10 | 90% na mesma chave | 16 | 5,61 | 29,30 | 33,66 | 6,00× |
| 2 | 50/50 | 90% na mesma chave | 1 | 4,34 | 20,98 | 20,73 | 4,84× |
| 2 | 50/50 | 90% na mesma chave | 4 | 4,24 | 23,47 | 24,40 | 5,75× |
| 2 | 50/50 | 90% na mesma chave | 16 | 4,01 | 24,42 | 24,65 | 6,15× |
| 4 | 100/0 | distribuídas | 1 | 4,70 | 22,05 | 36,02 | 7,67× |
| 4 | 100/0 | distribuídas | 4 | 3,96 | 24,21 | 25,59 | 6,46× |
| 4 | 100/0 | distribuídas | 16 | 3,81 | 39,58 | 37,48 | 10,39× |
| 4 | 90/10 | distribuídas | 1 | 3,88 | 18,69 | 22,54 | 5,81× |
| 4 | 90/10 | distribuídas | 4 | 3,09 | 22,62 | 23,01 | 7,44× |
| 4 | 90/10 | distribuídas | 16 | 3,10 | 36,96 | 34,41 | 11,94× |
| 4 | 50/50 | distribuídas | 1 | 3,50 | 13,94 | 11,12 | 3,99× |
| 4 | 50/50 | distribuídas | 4 | 4,01 | 18,73 | 18,65 | 4,67× |
| 4 | 50/50 | distribuídas | 16 | 3,78 | 28,63 | 27,62 | 7,57× |
| 4 | 0/100 | distribuídas | 1 | 4,52 | 11,50 | 10,26 | 2,54× |
| 4 | 0/100 | distribuídas | 4 | 3,07 | 16,04 | 14,20 | 5,22× |
| 4 | 0/100 | distribuídas | 16 | 2,99 | 23,11 | 22,47 | 7,74× |
| 4 | 90/10 | 90% na mesma chave | 1 | 4,10 | 18,14 | 21,92 | 5,35× |
| 4 | 90/10 | 90% na mesma chave | 4 | 4,19 | 21,36 | 23,55 | 5,62× |
| 4 | 90/10 | 90% na mesma chave | 16 | 4,13 | 16,30 | 24,13 | 5,84× |
| 4 | 50/50 | 90% na mesma chave | 1 | 3,61 | 17,27 | 12,06 | 4,79× |
| 4 | 50/50 | 90% na mesma chave | 4 | 3,34 | 16,65 | 14,11 | 4,99× |
| 4 | 50/50 | 90% na mesma chave | 16 | 3,20 | 13,53 | 14,53 | 4,54× |
| 8 | 100/0 | distribuídas | 1 | 3,14 | 46,94 | 49,84 | 15,85× |
| 8 | 100/0 | distribuídas | 4 | 2,83 | 20,66 | 24,59 | 8,70× |
| 8 | 100/0 | distribuídas | 16 | 2,87 | 41,59 | 42,72 | 14,89× |
| 8 | 90/10 | distribuídas | 1 | 2,77 | 11,53 | 15,29 | 5,52× |
| 8 | 90/10 | distribuídas | 4 | 2,38 | 18,33 | 21,94 | 9,23× |
| 8 | 90/10 | distribuídas | 16 | 2,43 | 37,99 | 40,24 | 16,55× |
| 8 | 50/50 | distribuídas | 1 | 2,44 | 8,34 | 7,22 | 3,42× |
| 8 | 50/50 | distribuídas | 4 | 2,81 | 14,23 | 12,35 | 5,06× |
| 8 | 50/50 | distribuídas | 16 | 2,88 | 31,08 | 32,30 | 11,23× |
| 8 | 0/100 | distribuídas | 1 | 2,82 | 7,11 | 6,78 | 2,52× |
| 8 | 0/100 | distribuídas | 4 | 2,35 | 11,35 | 7,75 | 4,84× |
| 8 | 0/100 | distribuídas | 16 | 2,43 | 26,06 | 25,52 | 10,74× |
| 8 | 90/10 | 90% na mesma chave | 1 | 2,69 | 11,82 | 13,76 | 5,11× |
| 8 | 90/10 | 90% na mesma chave | 4 | 2,83 | 15,67 | 16,27 | 5,76× |
| 8 | 90/10 | 90% na mesma chave | 16 | 2,79 | 11,55 | 15,39 | 5,51× |
| 8 | 50/50 | 90% na mesma chave | 1 | 2,52 | 10,51 | 8,07 | 4,17× |
| 8 | 50/50 | 90% na mesma chave | 4 | 2,37 | 13,02 | 8,32 | 5,49× |
| 8 | 50/50 | 90% na mesma chave | 16 | 2,40 | 8,77 | 7,63 | 3,66× |

#### Sem GC

| Threads | Leitura/escrita | Distribuição | Partições | Antes | Mutex | RwLock | Ganho |
|---:|---:|---|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 1 | 26,97 | 127,18 | 121,79 | 4,72× |
| 1 | 100/0 | distribuídas | 4 | 16,14 | 35,47 | 34,55 | 2,20× |
| 1 | 100/0 | distribuídas | 16 | 12,21 | 21,69 | 22,15 | 1,81× |
| 1 | 90/10 | distribuídas | 1 | 26,22 | 101,72 | 99,00 | 3,88× |
| 1 | 90/10 | distribuídas | 4 | 15,38 | 33,30 | 31,94 | 2,17× |
| 1 | 90/10 | distribuídas | 16 | 11,84 | 19,98 | 20,47 | 1,73× |
| 1 | 50/50 | distribuídas | 1 | 23,68 | 73,57 | 70,49 | 3,11× |
| 1 | 50/50 | distribuídas | 4 | 13,88 | 27,56 | 25,90 | 1,99× |
| 1 | 50/50 | distribuídas | 16 | 9,91 | 15,10 | 15,25 | 1,54× |
| 1 | 0/100 | distribuídas | 1 | 22,79 | 50,64 | 51,47 | 2,26× |
| 1 | 0/100 | distribuídas | 4 | 13,38 | 24,68 | 24,03 | 1,84× |
| 1 | 0/100 | distribuídas | 16 | 8,66 | 12,35 | 12,21 | 1,43× |
| 1 | 90/10 | 90% na mesma chave | 1 | 25,90 | 92,83 | 89,65 | 3,58× |
| 1 | 90/10 | 90% na mesma chave | 4 | 24,58 | 77,34 | 74,33 | 3,15× |
| 1 | 90/10 | 90% na mesma chave | 16 | 22,70 | 66,27 | 64,58 | 2,92× |
| 1 | 50/50 | 90% na mesma chave | 1 | 23,43 | 73,11 | 71,12 | 3,12× |
| 1 | 50/50 | 90% na mesma chave | 4 | 21,82 | 58,99 | 56,20 | 2,70× |
| 1 | 50/50 | 90% na mesma chave | 16 | 20,65 | 50,00 | 49,16 | 2,42× |
| 2 | 100/0 | distribuídas | 1 | 15,47 | 32,42 | 37,43 | 2,42× |
| 2 | 100/0 | distribuídas | 4 | 19,40 | 28,94 | 29,33 | 1,51× |
| 2 | 100/0 | distribuídas | 16 | 17,78 | 28,38 | 28,72 | 1,62× |
| 2 | 90/10 | distribuídas | 1 | 15,07 | 23,29 | 27,78 | 1,84× |
| 2 | 90/10 | distribuídas | 4 | 17,39 | 26,80 | 27,19 | 1,56× |
| 2 | 90/10 | distribuídas | 16 | 17,11 | 25,36 | 25,90 | 1,51× |
| 2 | 50/50 | distribuídas | 1 | 12,46 | 22,67 | 18,54 | 1,82× |
| 2 | 50/50 | distribuídas | 4 | 14,83 | 21,59 | 21,57 | 1,46× |
| 2 | 50/50 | distribuídas | 16 | 14,28 | 19,90 | 20,36 | 1,43× |
| 2 | 0/100 | distribuídas | 1 | 11,62 | 19,84 | 15,90 | 1,71× |
| 2 | 0/100 | distribuídas | 4 | 13,44 | 19,39 | 18,64 | 1,44× |
| 2 | 0/100 | distribuídas | 16 | 12,26 | 16,33 | 16,77 | 1,37× |
| 2 | 90/10 | 90% na mesma chave | 1 | 15,80 | 27,78 | 28,18 | 1,78× |
| 2 | 90/10 | 90% na mesma chave | 4 | 18,21 | 33,15 | 31,31 | 1,82× |
| 2 | 90/10 | 90% na mesma chave | 16 | 16,76 | 30,12 | 31,86 | 1,90× |
| 2 | 50/50 | 90% na mesma chave | 1 | 11,87 | 26,28 | 19,15 | 2,21× |
| 2 | 50/50 | 90% na mesma chave | 4 | 12,21 | 28,11 | 20,51 | 2,30× |
| 2 | 50/50 | 90% na mesma chave | 16 | 12,91 | 22,46 | 22,70 | 1,76× |
| 4 | 100/0 | distribuídas | 1 | 15,32 | 24,50 | 46,40 | 3,03× |
| 4 | 100/0 | distribuídas | 4 | 19,65 | 22,93 | 24,14 | 1,23× |
| 4 | 100/0 | distribuídas | 16 | 22,78 | 39,25 | 38,95 | 1,72× |
| 4 | 90/10 | distribuídas | 1 | 13,41 | 18,40 | 24,11 | 1,80× |
| 4 | 90/10 | distribuídas | 4 | 19,28 | 21,86 | 23,64 | 1,23× |
| 4 | 90/10 | distribuídas | 16 | 21,61 | 36,35 | 35,87 | 1,68× |
| 4 | 50/50 | distribuídas | 1 | 9,38 | 11,92 | 12,41 | 1,32× |
| 4 | 50/50 | distribuídas | 4 | 16,43 | 16,75 | 18,00 | 1,10× |
| 4 | 50/50 | distribuídas | 16 | 19,34 | 28,15 | 28,21 | 1,46× |
| 4 | 0/100 | distribuídas | 1 | 7,50 | 9,21 | 10,81 | 1,44× |
| 4 | 0/100 | distribuídas | 4 | 13,96 | 15,54 | 14,48 | 1,11× |
| 4 | 0/100 | distribuídas | 16 | 16,98 | 23,64 | 23,07 | 1,39× |
| 4 | 90/10 | 90% na mesma chave | 1 | 14,17 | 17,83 | 22,40 | 1,58× |
| 4 | 90/10 | 90% na mesma chave | 4 | 15,86 | 20,04 | 23,43 | 1,48× |
| 4 | 90/10 | 90% na mesma chave | 16 | 15,94 | 18,72 | 23,78 | 1,49× |
| 4 | 50/50 | 90% na mesma chave | 1 | 9,08 | 14,56 | 14,19 | 1,60× |
| 4 | 50/50 | 90% na mesma chave | 4 | 9,58 | 15,00 | 14,45 | 1,57× |
| 4 | 50/50 | 90% na mesma chave | 16 | 9,79 | 14,15 | 13,69 | 1,44× |
| 8 | 100/0 | distribuídas | 1 | 15,82 | 48,46 | 51,24 | 3,24× |
| 8 | 100/0 | distribuídas | 4 | 22,77 | 14,48 | 23,81 | 1,05× |
| 8 | 100/0 | distribuídas | 16 | 25,53 | 42,75 | 43,32 | 1,70× |
| 8 | 90/10 | distribuídas | 1 | 11,68 | 12,96 | 17,00 | 1,46× |
| 8 | 90/10 | distribuídas | 4 | 21,62 | 13,49 | 20,95 | 0,97× |
| 8 | 90/10 | distribuídas | 16 | 25,53 | 39,17 | 40,81 | 1,60× |
| 8 | 50/50 | distribuídas | 1 | 5,61 | 7,47 | 7,16 | 1,33× |
| 8 | 50/50 | distribuídas | 4 | 13,87 | 10,77 | 11,95 | 0,86× |
| 8 | 50/50 | distribuídas | 16 | 22,71 | 31,25 | 32,61 | 1,44× |
| 8 | 0/100 | distribuídas | 1 | 3,95 | 7,20 | 7,78 | 1,97× |
| 8 | 0/100 | distribuídas | 4 | 9,66 | 8,67 | 8,28 | 0,90× |
| 8 | 0/100 | distribuídas | 16 | 20,86 | 25,90 | 26,02 | 1,25× |
| 8 | 90/10 | 90% na mesma chave | 1 | 11,32 | 13,84 | 15,44 | 1,36× |
| 8 | 90/10 | 90% na mesma chave | 4 | 12,95 | 12,21 | 16,02 | 1,24× |
| 8 | 90/10 | 90% na mesma chave | 16 | 12,66 | 10,71 | 15,39 | 1,21× |
| 8 | 50/50 | 90% na mesma chave | 1 | 5,66 | 9,46 | 7,93 | 1,67× |
| 8 | 50/50 | 90% na mesma chave | 4 | 5,64 | 9,63 | 8,30 | 1,71× |
| 8 | 50/50 | 90% na mesma chave | 16 | 6,07 | 7,32 | 8,00 | 1,32× |
