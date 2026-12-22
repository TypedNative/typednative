# Shared com mapas sob contenção

**Linha de base histórica.** Consulte os [resultados após os dois P0](shared-map-p0.md) para a nova versão do compilador e do script, que dispensa o wrapper experimental.

Medição local de 14/12/2026 sobre a `main` em `74df48d8`. Windows x64, AMD Ryzen 7 7800X3D (8 núcleos, 16 threads lógicas), LLVM `-O2`.

**Vale implementar um `ConcurrentMap` particionado para acessos simultâneos a chaves distribuídas, desde que a operação não aloque uma closure a cada chamada.** Manter `Map` para uso exclusivo e comparar um lock único para pouca contenção. O protótipo mede a viabilidade da distribuição de locks e não define uma API pública.

## Decisão

- **Oito threads, metade leituras e metade atualizações, chaves distribuídas.** Ao reutilizar callbacks, a melhor mediana com 16 partições sobe de 7,17 para 30,80 milhões de operações/s com GC (4,30× sobre o melhor lock único) e de 7,11 para 31,17 sem GC (4,39×). Com quatro threads o ganho é de 2,15× nos dois modos. Com duas threads é de apenas 1,07× e 1,05×.
- **Custo das capturas.** Com a closure construída dentro do laço, o ganho de particionar na mesma carga de oito threads fica em 1,18× com GC e 4,05× sem GC. A contagem por amostra cai de 131.073 para 17 alocações ao criar dois callbacks por tarefa e reutilizá-los. Em `--no-gc` foram observadas 131.072 e 16 liberações no intervalo medido. A contagem exclui o descarte posterior ao cronômetro. O caminho de alocação gerenciada usa o lock global do heap em [tn_gc_alloc_gc_ex](../../crates/runtime-c/src/lib.rs). Esta comparação muda também a forma de chamar a closure e não isola o tempo do coletor.
- **Escolha do lock.** Com callbacks reutilizados e oito leitores sem escrita, um `RwLock` entrega 39,01 milhões de operações/s com GC contra 13,76 de um `Mutex`. Em 50/50 com oito threads, as 16 partições com `Mutex` e `RwLock` chegam a 30,38 e 30,80 com GC. A diferença é pequena frente à variação entre rodadas. Começar com `Mutex` por partição e manter a comparação com `RwLock` para cargas de leitura.
- **Limites.** Em 50/50 com 90% dos acessos à mesma chave e oito threads, o melhor resultado com GC e callbacks reutilizados cai de 9,55 para 6,93 ao particionar. Com uma thread e chaves distribuídas cai de 60,86 para 14,96. O protótipo usa uma sequência de desvios para selecionar a partição. Seu custo pesa mesmo sem contenção. Ganho relativo a um mapa disputado não implica superar a execução sequencial.
- **Variação.** Para 50/50 distribuído com GC e callbacks reutilizados, oito threads e 16 partições, a faixa observada foi de 28,01 a 31,21 com `Mutex` e de 18,19 a 31,42 com `RwLock`. Um único `Mutex` ficou entre 6,63 e 8,97. São mínimos e máximos de sete amostras, não percentis de latência.

## Próximo incremento

1. Resolver a captura paralela com um contrato restrito para a coleção. A captura direta de `Shared<Map<i32, i32>, Policy>` no `parallel for` falhou com `E4703`. A correção anterior do construtor resolveu a posse e o descarte. A propriedade `ThreadShareable` é independente. Evitar marcar todo `Shared<T>` ou todo `Map` como seguro. Exigir chaves, valores e alocador compatíveis, proteger cada acesso e impedir referências após o desbloqueio.
2. Prototipar operações diretas sem alocação por consulta ou atualização de chave existente. Usar seleção por índice a partir do hash, medir 1, 4 e 16 partições e contabilizar memória por partição. Separar leitura por cópia de leitura emprestada limitada ao lock.
3. Antes de estabilizar a API, testar inserção, crescimento, remoção, colisões, descarte de valores proprietários, latência p95/p99 e progresso de escritores. Repetir em Linux. A implementação atual de `RwLock` não prioriza escritores.

## Método e reprodução

O [benchmark](../../scripts/bench_shared_map.py) gera programas TypedNative, compila cada combinação de política, número de partições, GC e modo de callback e executa os binários um por vez. No diretório do projeto, com o compilador da revisão avaliada e a toolchain LLVM no ambiente, execute

```powershell
py -3 scripts/bench_shared_map.py --tn target/release/tn.exe --out target/shared-map
```

Cada diretório de modo contém o código gerado, `samples.csv` e `summary.csv`. Para a medição original foi usado o compilador de desenvolvimento da cópia isolada, com otimização `-O2` nos programas medidos.

- 8.192 chaves inteiras pré-carregadas. Cada leitura faz um `get`. Cada escrita executa `get`, incremento e `insert` da chave existente sob um único lock de escrita. Uma atualização conta como uma operação. O caso distribuído usa chaves pseudoaleatórias determinísticas. O concentrado direciona 90% dos acessos à chave zero. A seleção usa o resto da divisão da chave por 1, 4 ou 16.
- Oito tarefas de 16.384 operações com `grainsize: 1`. O número de IDs de thread distintos é conferido em cada execução. O relógio monotônico cobre despacho, trabalho e junção, sem a criação dos mapas e a verificação. A validação compara número de entradas, soma dos incrementos e soma ponderada por chave em cada partição com uma referência sequencial em Python.
- Uma execução de aquecimento por processo. Seis cargas em ordem fixa, sete repetições com ordem dos processos embaralhada por semente. Foram conferidas 4.032 amostras cronometradas, além dos aquecimentos. GC com configuração padrão ou `--no-gc`. A fase de coleta pode variar conforme a posição da carga no processo.
- O wrapper local `@thread_safe` contém exclusivamente mapas de inteiros já inicializados, acessados pelos locks reais de `Shared`. O modo `reuse` usa um endereço local por tarefa em dois callbacks síncronos que não escapam. É um controle experimental para avaliar o custo de capturas. Não há redimensionamento, remoção, nem compartilhamento desse endereço com outras tarefas.

## Medianas completas

Milhões de operações por segundo. O número ao lado do lock indica o total de partições. A última coluna divide a melhor mediana de 16 partições pela melhor mediana de uma partição na mesma linha. As políticas vencedoras podem diferir.

### Captura por operação sem GC

| Threads | Leitura/escrita | Chaves | Mutex 1 | Mutex 4 | Mutex 16 | RwLock 1 | RwLock 4 | RwLock 16 | 16 ÷ 1 |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 26,00 | 15,20 | 12,21 | 26,97 | 16,14 | 11,96 | 0,45× |
| 1 | 90/10 | distribuídas | 26,22 | 15,26 | 11,84 | 25,95 | 15,38 | 11,68 | 0,45× |
| 1 | 50/50 | distribuídas | 23,68 | 13,81 | 9,91 | 23,50 | 13,88 | 9,66 | 0,42× |
| 1 | 0/100 | distribuídas | 21,21 | 13,20 | 8,60 | 22,79 | 13,38 | 8,66 | 0,38× |
| 1 | 90/10 | 90% na mesma | 25,10 | 23,11 | 22,70 | 25,90 | 24,58 | 21,59 | 0,88× |
| 1 | 50/50 | 90% na mesma | 23,42 | 20,32 | 20,65 | 23,43 | 21,82 | 19,40 | 0,88× |
| 2 | 100/0 | distribuídas | 15,14 | 18,12 | 17,78 | 15,47 | 19,40 | 17,77 | 1,15× |
| 2 | 90/10 | distribuídas | 13,63 | 16,50 | 17,11 | 15,07 | 17,39 | 16,33 | 1,14× |
| 2 | 50/50 | distribuídas | 11,71 | 14,32 | 14,28 | 12,46 | 14,83 | 13,11 | 1,15× |
| 2 | 0/100 | distribuídas | 10,78 | 13,44 | 12,26 | 11,62 | 13,39 | 11,82 | 1,06× |
| 2 | 90/10 | 90% na mesma | 14,17 | 16,04 | 16,76 | 15,80 | 18,21 | 16,12 | 1,06× |
| 2 | 50/50 | 90% na mesma | 10,96 | 11,92 | 12,57 | 11,87 | 12,21 | 12,91 | 1,09× |
| 4 | 100/0 | distribuídas | 10,01 | 19,61 | 22,78 | 15,32 | 19,65 | 21,88 | 1,49× |
| 4 | 90/10 | distribuídas | 9,42 | 18,94 | 21,61 | 13,41 | 19,28 | 19,75 | 1,61× |
| 4 | 50/50 | distribuídas | 7,37 | 16,43 | 19,34 | 9,38 | 16,04 | 19,05 | 2,06× |
| 4 | 0/100 | distribuídas | 6,13 | 13,96 | 16,98 | 7,50 | 13,15 | 16,61 | 2,26× |
| 4 | 90/10 | 90% na mesma | 9,55 | 10,35 | 10,70 | 14,17 | 15,86 | 15,94 | 1,13× |
| 4 | 50/50 | 90% na mesma | 7,37 | 7,98 | 8,05 | 9,08 | 9,58 | 9,79 | 1,08× |
| 8 | 100/0 | distribuídas | 6,19 | 18,02 | 25,11 | 15,82 | 22,77 | 25,53 | 1,61× |
| 8 | 90/10 | distribuídas | 5,49 | 17,08 | 25,00 | 11,68 | 21,62 | 25,53 | 2,19× |
| 8 | 50/50 | distribuídas | 4,36 | 12,07 | 22,71 | 5,61 | 13,87 | 22,62 | 4,05× |
| 8 | 0/100 | distribuídas | 3,87 | 9,66 | 20,04 | 3,95 | 8,26 | 20,86 | 5,28× |
| 8 | 90/10 | 90% na mesma | 5,78 | 6,52 | 6,62 | 11,32 | 12,95 | 12,66 | 1,12× |
| 8 | 50/50 | 90% na mesma | 4,49 | 5,02 | 4,91 | 5,66 | 5,64 | 6,07 | 1,07× |

### Captura por operação com GC

| Threads | Leitura/escrita | Chaves | Mutex 1 | Mutex 4 | Mutex 16 | RwLock 1 | RwLock 4 | RwLock 16 | 16 ÷ 1 |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 10,19 | 8,12 | 6,80 | 9,89 | 7,93 | 6,73 | 0,67× |
| 1 | 90/10 | distribuídas | 8,20 | 5,10 | 4,47 | 7,86 | 5,01 | 4,57 | 0,56× |
| 1 | 50/50 | distribuídas | 7,45 | 7,58 | 6,04 | 7,11 | 7,61 | 5,98 | 0,81× |
| 1 | 0/100 | distribuídas | 12,83 | 5,19 | 3,85 | 12,47 | 5,18 | 4,12 | 0,32× |
| 1 | 90/10 | 90% na mesma | 8,91 | 10,18 | 9,72 | 9,01 | 9,93 | 9,53 | 1,08× |
| 1 | 50/50 | 90% na mesma | 6,78 | 6,38 | 5,51 | 7,03 | 6,13 | 5,98 | 0,85× |
| 2 | 100/0 | distribuídas | 5,62 | 5,38 | 4,88 | 5,34 | 5,34 | 4,89 | 0,87× |
| 2 | 90/10 | distribuídas | 4,69 | 3,89 | 3,71 | 4,58 | 4,04 | 3,59 | 0,79× |
| 2 | 50/50 | distribuídas | 4,31 | 5,35 | 4,81 | 4,31 | 5,31 | 4,83 | 1,12× |
| 2 | 0/100 | distribuídas | 5,96 | 4,09 | 3,51 | 5,84 | 3,80 | 3,43 | 0,59× |
| 2 | 90/10 | 90% na mesma | 5,03 | 5,78 | 5,61 | 5,16 | 5,47 | 5,24 | 1,09× |
| 2 | 50/50 | 90% na mesma | 4,34 | 4,24 | 4,01 | 4,07 | 4,05 | 3,42 | 0,92× |
| 4 | 100/0 | distribuídas | 4,70 | 3,96 | 3,81 | 4,22 | 3,89 | 3,75 | 0,81× |
| 4 | 90/10 | distribuídas | 3,88 | 3,09 | 3,10 | 3,75 | 3,07 | 2,86 | 0,80× |
| 4 | 50/50 | distribuídas | 3,50 | 3,96 | 3,78 | 3,47 | 4,01 | 3,64 | 1,08× |
| 4 | 0/100 | distribuídas | 4,30 | 3,05 | 2,99 | 4,52 | 3,07 | 2,96 | 0,66× |
| 4 | 90/10 | 90% na mesma | 4,10 | 4,19 | 4,13 | 3,78 | 4,05 | 4,00 | 1,01× |
| 4 | 50/50 | 90% na mesma | 3,61 | 3,34 | 3,20 | 3,35 | 3,15 | 3,05 | 0,89× |
| 8 | 100/0 | distribuídas | 3,14 | 2,83 | 2,75 | 3,01 | 2,82 | 2,87 | 0,91× |
| 8 | 90/10 | distribuídas | 2,77 | 2,34 | 2,40 | 2,40 | 2,38 | 2,43 | 0,88× |
| 8 | 50/50 | distribuídas | 2,44 | 2,74 | 2,88 | 2,34 | 2,81 | 2,85 | 1,18× |
| 8 | 0/100 | distribuídas | 2,80 | 2,26 | 2,43 | 2,82 | 2,35 | 2,41 | 0,86× |
| 8 | 90/10 | 90% na mesma | 2,69 | 2,83 | 2,79 | 2,69 | 2,81 | 2,79 | 1,04× |
| 8 | 50/50 | 90% na mesma | 2,52 | 2,29 | 2,40 | 2,41 | 2,37 | 2,26 | 0,95× |

### Callbacks reutilizados sem GC

| Threads | Leitura/escrita | Chaves | Mutex 1 | Mutex 4 | Mutex 16 | RwLock 1 | RwLock 4 | RwLock 16 | 16 ÷ 1 |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 84,75 | 29,83 | 17,87 | 87,25 | 30,38 | 19,22 | 0,22× |
| 1 | 90/10 | distribuídas | 74,65 | 28,43 | 17,07 | 45,64 | 28,66 | 17,94 | 0,24× |
| 1 | 50/50 | distribuídas | 65,48 | 25,56 | 14,46 | 53,54 | 25,30 | 14,53 | 0,22× |
| 1 | 0/100 | distribuídas | 52,34 | 24,03 | 12,43 | 46,53 | 22,89 | 12,76 | 0,24× |
| 1 | 90/10 | 90% na mesma | 74,12 | 62,37 | 53,38 | 70,24 | 62,39 | 55,74 | 0,75× |
| 1 | 50/50 | 90% na mesma | 64,79 | 55,49 | 43,89 | 59,53 | 49,21 | 46,03 | 0,71× |
| 2 | 100/0 | distribuídas | 25,82 | 26,35 | 26,85 | 47,38 | 27,85 | 26,43 | 0,57× |
| 2 | 90/10 | distribuídas | 21,18 | 24,40 | 24,96 | 30,83 | 24,85 | 24,77 | 0,81× |
| 2 | 50/50 | distribuídas | 18,84 | 21,30 | 20,29 | 19,38 | 20,76 | 20,01 | 1,05× |
| 2 | 0/100 | distribuídas | 15,73 | 18,22 | 17,39 | 19,68 | 18,69 | 16,93 | 0,88× |
| 2 | 90/10 | 90% na mesma | 23,90 | 24,02 | 28,03 | 31,71 | 28,35 | 29,03 | 0,92× |
| 2 | 50/50 | 90% na mesma | 17,67 | 20,55 | 18,98 | 21,86 | 19,47 | 21,40 | 0,98× |
| 4 | 100/0 | distribuídas | 20,11 | 21,58 | 36,42 | 39,59 | 22,87 | 35,25 | 0,92× |
| 4 | 90/10 | distribuídas | 15,94 | 20,26 | 33,87 | 18,86 | 22,72 | 34,29 | 1,82× |
| 4 | 50/50 | distribuídas | 12,88 | 16,14 | 27,24 | 10,56 | 17,41 | 27,68 | 2,15× |
| 4 | 0/100 | distribuídas | 12,71 | 13,45 | 23,73 | 10,65 | 13,79 | 22,93 | 1,87× |
| 4 | 90/10 | 90% na mesma | 17,57 | 13,96 | 16,48 | 19,57 | 19,41 | 21,43 | 1,09× |
| 4 | 50/50 | 90% na mesma | 16,50 | 10,87 | 13,32 | 11,49 | 11,30 | 12,68 | 0,81× |
| 8 | 100/0 | distribuídas | 11,49 | 14,37 | 37,84 | 38,11 | 25,23 | 41,42 | 1,09× |
| 8 | 90/10 | distribuídas | 9,48 | 13,49 | 35,98 | 11,05 | 22,02 | 37,61 | 3,40× |
| 8 | 50/50 | distribuídas | 7,11 | 10,25 | 29,51 | 6,44 | 12,42 | 31,17 | 4,39× |
| 8 | 0/100 | distribuídas | 5,90 | 8,35 | 24,26 | 5,45 | 8,15 | 25,76 | 4,36× |
| 8 | 90/10 | 90% na mesma | 9,26 | 10,08 | 9,56 | 12,39 | 13,53 | 14,85 | 1,20× |
| 8 | 50/50 | 90% na mesma | 6,96 | 8,33 | 6,97 | 6,65 | 6,61 | 8,33 | 1,20× |

### Callbacks reutilizados com GC

| Threads | Leitura/escrita | Chaves | Mutex 1 | Mutex 4 | Mutex 16 | RwLock 1 | RwLock 4 | RwLock 16 | 16 ÷ 1 |
|---:|---:|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100/0 | distribuídas | 87,28 | 29,80 | 19,03 | 74,86 | 28,07 | 18,36 | 0,22× |
| 1 | 90/10 | distribuídas | 71,20 | 29,06 | 18,01 | 62,53 | 27,71 | 17,30 | 0,25× |
| 1 | 50/50 | distribuídas | 60,86 | 23,90 | 14,96 | 58,06 | 24,43 | 14,06 | 0,25× |
| 1 | 0/100 | distribuídas | 50,34 | 23,31 | 12,92 | 44,51 | 23,14 | 12,29 | 0,26× |
| 1 | 90/10 | 90% na mesma | 73,40 | 59,25 | 55,90 | 71,03 | 58,33 | 50,80 | 0,76× |
| 1 | 50/50 | 90% na mesma | 66,77 | 55,04 | 43,78 | 60,01 | 52,87 | 44,10 | 0,66× |
| 2 | 100/0 | distribuídas | 23,96 | 25,57 | 25,89 | 39,85 | 27,56 | 25,42 | 0,65× |
| 2 | 90/10 | distribuídas | 21,42 | 24,33 | 24,45 | 28,69 | 25,05 | 24,08 | 0,85× |
| 2 | 50/50 | distribuídas | 16,46 | 19,74 | 19,65 | 18,42 | 20,81 | 19,59 | 1,07× |
| 2 | 0/100 | distribuídas | 16,62 | 17,31 | 16,95 | 17,88 | 18,34 | 16,74 | 0,95× |
| 2 | 90/10 | 90% na mesma | 23,76 | 23,02 | 26,95 | 28,24 | 28,25 | 30,37 | 1,08× |
| 2 | 50/50 | 90% na mesma | 19,08 | 17,30 | 20,34 | 20,60 | 19,15 | 21,73 | 1,05× |
| 4 | 100/0 | distribuídas | 27,76 | 20,48 | 34,29 | 36,74 | 26,41 | 36,16 | 0,98× |
| 4 | 90/10 | distribuídas | 16,07 | 19,24 | 33,35 | 20,10 | 24,33 | 33,55 | 1,67× |
| 4 | 50/50 | distribuídas | 12,81 | 17,05 | 27,56 | 11,27 | 18,08 | 26,13 | 2,15× |
| 4 | 0/100 | distribuídas | 12,80 | 14,72 | 23,63 | 9,43 | 13,62 | 22,81 | 1,85× |
| 4 | 90/10 | 90% na mesma | 19,36 | 16,99 | 17,23 | 20,19 | 19,58 | 22,10 | 1,09× |
| 4 | 50/50 | 90% na mesma | 15,97 | 14,03 | 14,03 | 12,07 | 12,59 | 13,52 | 0,88× |
| 8 | 100/0 | distribuídas | 13,76 | 15,30 | 38,18 | 39,01 | 25,04 | 39,53 | 1,01× |
| 8 | 90/10 | distribuídas | 10,63 | 13,71 | 35,92 | 11,69 | 21,86 | 37,25 | 3,19× |
| 8 | 50/50 | distribuídas | 7,17 | 10,46 | 30,38 | 6,18 | 11,51 | 30,80 | 4,30× |
| 8 | 0/100 | distribuídas | 7,78 | 8,29 | 25,58 | 5,64 | 8,14 | 24,70 | 3,29× |
| 8 | 90/10 | 90% na mesma | 13,10 | 9,97 | 9,58 | 12,48 | 12,38 | 14,15 | 1,08× |
| 8 | 50/50 | 90% na mesma | 9,55 | 9,06 | 6,65 | 6,62 | 6,23 | 6,93 | 0,73× |
