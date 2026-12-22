# Resultados — Slice dinâmico com guardas

2026-11-28. Compilador imutável `853e05bdc33f68931c671a276daf5fc8b2c78d9ea6d68c0d69bb29a5b27901a3`, mesmo fonte, LLVM genérico O2, opção0/1, oito blocos ABBA/BAAB por par. **Experimento desligado por padrão.**

A versão ligada gera vetores reais e melhora as malhas disjuntas de 4097/262145 elementos. Loops vazios, unitários e o controle sobreposto apresentam regressões consistentes. Isso impede promoção global. Os casos de17 elementos disjuntos variam entre tipos/modos e entre blocos; não sustentam uma alegação geral de ganho.

| Tipo/modo | n | Sobreposição | Desligado (ms) | Ligado (ms) | Razão desligado/ligado | Blocos favoráveis |
|---|---:|---|---:|---:|---:|---:|
| f32/gc | 0 | não | 2.177 | 6.156 | 0.354× | 0/8 |
| f32/gc | 1 | não | 1.225 | 6.519 | 0.188× | 0/8 |
| f32/gc | 17 | não | 2.007 | 1.985 | 1.011× | 6/8 |
| f32/gc | 4097 | não | 1.142 | 0.254 | 4.502× | 8/8 |
| f32/gc | 262145 | não | 2.603 | 0.770 | 3.380× | 8/8 |
| f32/gc | 17 | sim | 1.614 | 3.579 | 0.451× | 0/8 |
| f32/no_gc | 0 | não | 2.128 | 6.003 | 0.354× | 0/8 |
| f32/no_gc | 1 | não | 1.056 | 6.182 | 0.171× | 0/8 |
| f32/no_gc | 17 | não | 2.024 | 1.997 | 1.013× | 6/8 |
| f32/no_gc | 4097 | não | 1.136 | 0.248 | 4.587× | 8/8 |
| f32/no_gc | 262145 | não | 2.630 | 0.698 | 3.771× | 8/8 |
| f32/no_gc | 17 | sim | 1.706 | 3.366 | 0.507× | 0/8 |
| f64/gc | 0 | não | 2.174 | 6.258 | 0.347× | 0/8 |
| f64/gc | 1 | não | 1.055 | 6.203 | 0.170× | 0/8 |
| f64/gc | 17 | não | 1.971 | 2.008 | 0.982× | 2/8 |
| f64/gc | 4097 | não | 1.193 | 0.580 | 2.058× | 8/8 |
| f64/gc | 262145 | não | 2.970 | 1.457 | 2.038× | 8/8 |
| f64/gc | 17 | sim | 1.663 | 3.571 | 0.466× | 0/8 |
| f64/no_gc | 0 | não | 2.186 | 6.205 | 0.352× | 0/8 |
| f64/no_gc | 1 | não | 1.109 | 6.287 | 0.176× | 0/8 |
| f64/no_gc | 17 | não | 2.104 | 2.010 | 1.047× | 3/8 |
| f64/no_gc | 4097 | não | 1.175 | 0.605 | 1.941× | 8/8 |
| f64/no_gc | 262145 | não | 2.933 | 1.520 | 1.930× | 8/8 |
| f64/no_gc | 17 | sim | 1.683 | 3.450 | 0.488× | 0/8 |

Razão maior que1 favorece a transformação. Os tempos são intervalos totais com contagens de repetição distintas conforme o tamanho: não comparar diretamente ms entre linhas. As contagens exatas constam em `samples.json` e `run.py`.

768 amostras stock,48 aquecimentos separados,112 execuções funcionais e8 controles com adulteração compensatória rejeitados. Cada execução confere os dois buffers completos, incluindo caudas intactas. A reconciliação independente verificou68.169.984 comparações de campos nas amostras stock, todos os logs/ordens/medianas e os hashes de6 entradas e8 conjuntos executável/IR bruto/IR otimizado.

O helper C usa malloc para fornecer buffers válidos e estáveis a slices trusted; esse domínio não integra contadores de alocação TN. Inicialização, leitura de ambiente, frequência do relógio, referência C, auditoria e liberações estão fora do intervalo. O intervalo contém a malha externa, chamadas do kernel e a mesma barreira C opaca nos dois braços. Não há chamadas diagnósticas de rota nas amostras stock.

Há evidência de uma mudança de inlining: no LLVM O2 de `f32/gc`, o `main` do braço0 contém o corpo escalar incorporado e nenhuma chamada ao kernel; no braço1 conserva uma chamada ao kernel, cujo corpo ampliado contém os vetores. Isso oferece uma explicação para parte do custo em loops curtos, mas não isola causalmente todo o efeito de layout/inlining. Não atribuímos a perda inteira às comparações da guarda.

Próxima otimização sugerida: preservar um caminho chamador barato para contagens pequenas e estudar a interação entre duplicação, limiar de rentabilidade e inlining. Inserir apenas um teste de tamanho antes das guardas pode não recuperar o inlining perdido. Preservar estes resultados como controle negativo e repetir os mesmos pares após qualquer mudança.

Esses ganhos não demonstram melhora do ECS, de pressão de GC ou do alocador. Não houve mudança no algoritmo da aplicação, no runtime ou na ABI pública. GC/noGC são modos de compilação do mesmo benchmark de execução de loops.

Dados brutos e provas: `target/delivery/manifest.json`, `samples.json`, `summary.json`, logs individuais e módulos LLVM; comandos e verificações em `README.md` e `verify.py`.


A primeira coorte, compilador424, permanece em `target/final1/` e
[RESULTS-initial.md](RESULTS-initial.md), incluindo todas as perdas. As duas
coortes juntas têm1536amostras stock/96aquecimentos/224execuções funcionais/
16controles de adulteração rejeitados, e136.339.968 comparações de campos stock.
Não foram agrupadas para fabricar uma mediana final: a tabela acima usa apenas
os768 resultados do pin853. Ambos os conjuntos foram reconciliados separadamente.

A ampliação do IR também afeta inlining. O controle escalar é incorporado no main
inspecionado; o braço vetorizado conserva uma chamada ao kernel. Isso deve ser
resolvido junto ao limiar de rentabilidade, sem supor que um teste `n>=N` sozinho
vai recuperar o caminho curto.

Custo do compilador (CLI dev/debug, fonte pequeno e ECS importado, sem link):

| Coorte | Caso | Razão anterior/novo | Blocos favoráveis | Interpretação |
|---|---|---:|---:|---|
|424 vs baseline, opção desligada|ECS|0,95913|0/8|Regressão inicial4,26%, preservada|
|853 vs baseline, opção desligada|ECS|1,00158|3/8|Sem ganho demonstrado; custo mediano praticamente igual|
|853 vs baseline, opção desligada|pequeno|0,99162|5/8|Variável; bloco desfavorável0,210 retido|

Os atalhos do emissor evitam consultar o mecanismo dinâmico quando está inativo.
O primeiro IR e os8 módulos do pin final têm conteúdo idêntico após normalizar
apenas apresentações de nova linha da CLI. Isso não equivale a uma afirmação de
bytes PE idênticos após relink.


O terceiro estudo CLI usa o mesmo pin853, opção0/1: pequeno0,97493 (2/8blocos
favoráveis), ECS1,02713 (6/8). Variação entre estudos e os intervalos por bloco
impedem atribuir ganho de compilação à análise extra. Os192 registros CLI,
hashes, ordens e6 linhas de resumo foram reconciliados independentemente em
`verify_compile.py`; as fontes importadas do ECS não foram alteradas.

Gates: pin424 passou2370/2370; pin final853 passou2370/2371, com uma única
falha no teste C de processos (`write_gone`, espera400ms). O teste inteiro,
inalterado, passou2/2 no replay isolado. O corpus final com a opção ligada
passou2302/2302; os9 testes específicos e build/check/clippy/fmt/doctests passam.
A entrega mantém explícita essa limitação da suíte final; não declara passe
integral limpo do pin853.
