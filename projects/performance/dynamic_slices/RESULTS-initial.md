# Resultados — Slice dinâmico com guardas

2026-11-28. Compilador imutável `424995649a8c9d04040f91a717b267b9a2a4607ce645f968838cc5948ebe6eed`, mesmo fonte, LLVM genérico O2, opção0/1, oito blocos ABBA/BAAB por par. **Experimento desligado por padrão.**

A versão ligada gera vetores reais e melhora as malhas disjuntas de 4097/262145 elementos. Loops vazios, unitários e o controle sobreposto apresentam regressões consistentes. Isso impede promoção global. Os quatro casos de17 elementos disjuntos são mistos; não são tratados como ganho.

| Tipo/modo | n | Sobreposição | Desligado (ms) | Ligado (ms) | Razão desligado/ligado | Blocos favoráveis |
|---|---:|---|---:|---:|---:|---:|
| f32/gc | 0 | não | 2.252 | 6.246 | 0.361× | 0/8 |
| f32/gc | 1 | não | 1.187 | 6.571 | 0.181× | 0/8 |
| f32/gc | 17 | não | 2.272 | 2.305 | 0.986× | 3/8 |
| f32/gc | 4097 | não | 1.240 | 0.259 | 4.796× | 8/8 |
| f32/gc | 262145 | não | 3.154 | 0.841 | 3.750× | 8/8 |
| f32/gc | 17 | sim | 2.024 | 3.710 | 0.546× | 0/8 |
| f32/no_gc | 0 | não | 2.211 | 6.357 | 0.348× | 0/8 |
| f32/no_gc | 1 | não | 1.167 | 7.107 | 0.164× | 0/8 |
| f32/no_gc | 17 | não | 2.298 | 2.155 | 1.066× | 7/8 |
| f32/no_gc | 4097 | não | 1.291 | 0.272 | 4.743× | 8/8 |
| f32/no_gc | 262145 | não | 2.832 | 0.762 | 3.717× | 8/8 |
| f32/no_gc | 17 | sim | 1.676 | 3.207 | 0.523× | 0/8 |
| f64/gc | 0 | não | 2.209 | 6.341 | 0.348× | 0/8 |
| f64/gc | 1 | não | 1.124 | 6.210 | 0.181× | 0/8 |
| f64/gc | 17 | não | 2.021 | 2.161 | 0.935× | 1/8 |
| f64/gc | 4097 | não | 1.243 | 0.606 | 2.053× | 8/8 |
| f64/gc | 262145 | não | 3.008 | 1.614 | 1.863× | 8/8 |
| f64/gc | 17 | sim | 1.660 | 3.580 | 0.464× | 0/8 |
| f64/no_gc | 0 | não | 2.231 | 6.172 | 0.361× | 0/8 |
| f64/no_gc | 1 | não | 1.083 | 7.082 | 0.153× | 0/8 |
| f64/no_gc | 17 | não | 2.307 | 2.348 | 0.982× | 4/8 |
| f64/no_gc | 4097 | não | 1.270 | 0.627 | 2.026× | 8/8 |
| f64/no_gc | 262145 | não | 3.555 | 1.689 | 2.105× | 8/8 |
| f64/no_gc | 17 | sim | 1.787 | 3.624 | 0.493× | 0/8 |

Razão maior que1 favorece a transformação. Os tempos são intervalos totais com contagens de repetição distintas conforme o tamanho: não comparar diretamente ms entre linhas. As contagens exatas constam em `samples.json` e `run.py`.

768 amostras stock,48 aquecimentos separados,112 execuções funcionais e8 controles com adulteração compensatória rejeitados. Cada execução confere os dois buffers completos, incluindo caudas intactas. A reconciliação independente verificou68.169.984 comparações de campos nas amostras stock, todos os logs/ordens/medianas e os hashes de6 entradas e8 conjuntos executável/IR bruto/IR otimizado.

O helper C usa malloc para fornecer buffers válidos e estáveis a slices trusted; esse domínio não integra contadores de alocação TN. Inicialização, leitura de ambiente, frequência do relógio, referência C, auditoria e liberações estão fora do intervalo. O intervalo contém a malha externa, chamadas do kernel e a mesma barreira C opaca nos dois braços. Não há chamadas diagnósticas de rota nas amostras stock.

Há evidência de uma mudança de inlining: no LLVM O2 de `f32/gc`, o `main` do braço0 contém o corpo escalar incorporado e nenhuma chamada ao kernel; no braço1 conserva uma chamada ao kernel, cujo corpo ampliado contém os vetores. Isso oferece uma explicação para parte do custo em loops curtos, mas não isola causalmente todo o efeito de layout/inlining. Não atribuímos a perda inteira às comparações da guarda.

Próxima otimização sugerida: preservar um caminho chamador barato para contagens pequenas e estudar a interação entre duplicação, limiar de rentabilidade e inlining. Inserir apenas um teste de tamanho antes das guardas pode não recuperar o inlining perdido. Preservar estes resultados como controle negativo e repetir os mesmos pares após qualquer mudança.

Esses ganhos não demonstram melhora do ECS, de pressão de GC ou do alocador. Não houve mudança no algoritmo da aplicação, no runtime ou na ABI pública. GC/noGC são modos de compilação do mesmo benchmark de execução de loops.

Dados brutos e provas: `target/final1/manifest.json`, `samples.json`, `summary.json`, logs individuais e módulos LLVM; comandos e verificações em `README.md` e `verify.py`.
