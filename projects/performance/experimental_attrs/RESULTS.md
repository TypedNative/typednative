# Resultados: atributos experimentais e composição

2026-11-28. Baseline853e05bd. Primeiro candidatoa05c9fe9; candidato finale8708a51. Binários CLI dev/debug, LLVM genérico, nenhuma mudança no algoritmo do ECS.

| Coorte | Fonte | Antigo (ms) | Novo (ms) | Antigo/novo | Blocos favoráveis | Intervalo por bloco |
|---|---|---:|---:|---:|---:|---|
| final | small | 40.392 | 38.172 | 1.05814 | 5/8 | 0.782–1.210 |
| final | ecs | 948.791 | 984.346 | 0.96388 | 3/8 | 0.876–1.027 |
| recheck | small | 30.938 | 31.544 | 0.98076 | 3/8 | 0.949–1.019 |
| recheck | ecs | 945.533 | 989.366 | 0.95570 | 1/8 | 0.917–1.029 |
| delivery | small | 30.258 | 29.395 | 1.02936 | 5/8 | 0.957–1.047 |
| delivery | ecs | 971.659 | 974.361 | 0.99723 | 4/8 | 0.938–1.047 |

As duas primeiras coortes mostraram custo adicional mediano de3,75%/4,64% no ECS. Não foram descartadas nem agregadas para esconder a perda. A validação passou a usar uma lista vazia, sem inicializar um conjunto com seed de hash em cada lista de atributos sem solicitações. A coorte final ficou0,28% mais lenta no ECS,4/8 blocos favoráveis e4/8 desfavoráveis; não demonstra diferença consistente. O caso pequeno final também é variável.

Essa comparação não isola alterações de layout do próprio binário Rust e não prova custo zero universal. Não há alegação de ganho de compilação ou ganho de execução do ECS. O resultado final justifica manter a mudança de validação simples e registrar os limites de medição.

Cada coorte tem64 observações CLI/2 fontes/8 blocos por fonte. As192 observações,6 resumos, ordens e hashes foram reconciliados independentemente. Cada preparação verificou16 módulos LLVM/8 pares: todos os24 pares das3 coortes têm conteúdo bruto idêntico entre compiladores após normalizar apenas apresentação de nova linha da CLI. Instruções vetoriais O2 continuam presentes somente nos casos habilitados.

A anotação seleciona algoritmos existentes. Os16 testes novos e o corpus validam separadamente os pedidos por definição, efeitos em métodos/genéricos, cache0/1/2, GC/noGC, composição, reflexão, conflitos, grupos aninhados e diagnósticos que não podem desaparecer na remoção de testes nativos. O custo extra de repetir a análise de frontend para pedidos explícitos de owner slots continua documentado; essas fontes de controle não têm pedidos novos.

Dados: target/final, target/recheck e target/delivery, manifest.json e timing.json, módulos e logs individuais; compare.py, compare_delivery.py e verify.py. Nenhum dado inicial foi sobrescrito.
