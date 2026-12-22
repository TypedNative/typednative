# Oportunidades medidas em vec, mat e SIMD

Investigação de 2026-11-26 na branch `codex/borrow-safety-no-gc`. O trabalho anterior foi commitado em **be60071d**. Esta etapa adiciona benchmarks e experimentos; não altera compilador, runtime de produção, ABI ou especificações.

A principal oportunidade é a colocação de retornos de valores nativos: um `vec4` nomeado ainda ganha um bloco Heap+Owned por chamada. A matemática vetorial direta já é competitiva. No SIMD sobre slices, chamadas externas aos guards são um segundo custo demonstrado.

## Método e evidência

**4704 amostras stock**: 3696 na suíte principal, 504 no retorno por destino e 504 no guard LLVM. São 1188 verificações completas de borda/conteúdo na suíte, 72 no destino e 108 no guard; 132 execuções de contadores principais e 12 verificações adicionais de contadores no tamanho grande. Os testes de destino incluem seus próprios binários contados.

Cada configuração tem 21 amostras após duas execuções de aquecimento, em processos novos e ordem intercalada aleatória. Builds terminam antes de cronometrar; contadores e observadores rodam separadamente. O cronômetro cobre apenas as rodadas do kernel. Alocação inicial, preenchimento, verificação de todos os campos e checksum ficam fora. Chamadas opacas antes de cada rodada impedem eliminar trabalho repetido, sem LTO.

Perfis: O2 genérico e O2 com CPU nativa nas três linguagens. FP estrito, sem reassociação ou contração FMA; não usamos `fast_math`. A máquina expõe AVX2 e AVX-512, então os resultados native não devem ser extrapolados para outro alvo. O Assembly foi emitido com os mesmos flags relevantes de TN, incluindo `-fno-slp-vectorize`; nenhuma instrução FMA foi encontrada nos três arquivos native examinados.

C/Rust usam intrinsics x86 explícitos para vetores/SIMD; em Rust esses acessos são `unsafe` com limites assegurados pelos laços do benchmark. TN usa suas operações seguras. Portanto, as diferenças de guarda e otimização fazem parte desta comparação de APIs; não representam uma comparação entre três APIs igualmente verificadas pelo compilador. O caso escalar Rust usa indexação segura.

Os dados são frações binárias exatas, com lanes diferentes, e o oráculo Python usa numeradores inteiros independentes. Cada saída é checada campo a campo e pelo checksum. Não é uma suíte IEEE de NaN, infinitos, subnormais ou signed zero. Um controle C troca +1/-1 em dois campos, preserva a soma e deve falhar na comparação de campos.

Bordas N=0,1,3,4,7,8,9,17,257, três rodadas, O0/O2 genérico e O2 nativo, GC/no-GC. Caudas SIMD têm execução escalar. `vec3` usa stride 16 B, `vec4` 16 B e `mat4` 64 B; XYZ compacto usa 12 B nas três linguagens e é tratado separadamente.

Na API atual, o fixture SIMD usa índice i32 em TN e converte o limite uma vez antes do laço de blocos; C/Rust usam size_t/usize. Não há cast por lane. O construtor SIMD explicita f32 e todas as lanes, evitando que literais sem contexto virem f64. Essas são diferenças de ergonomia observadas, sem alteração de API nesta etapa.

Workloads: cache N=256/R=2048; stream N=65536/R=32. A fábrica e seu controle inline usam R=64 e R=4 respectivamente nos dois tamanhos para limitar as alocações; a comparação factory/destino/inline usa **as mesmas rodadas**. O conjunto stream tem até cerca de 3 MiB nos três buffers e pode caber na cache; o nome não implica saturação da DRAM.

## Comparação nativa, tamanho grande

Medianas em ms. Os resultados genéricos, cache, p95 e extremos permanecem em `target/final/results.json`. Não há ranking universal das linguagens.

| Caso | Rodadas | C | Rust | TN GC | TN no-GC |
|---|---:|---:|---:|---:|---:|
| vec4_axpy | 32 | 1.3867 | 1.2840 | 1.1445 | 1.2069 |
| vec3_padded | 32 | 1.2813 | 1.2832 | 1.2850 | 1.3356 |
| vec4_dot_ordered | 32 | 2.3459 | 2.7424 | 1.6648 | 1.5905 |
| mat4_transform | 32 | 2.0044 | 2.2035 | 2.0900 | 2.1283 |
| simd4 | 32 | 0.2271 | 0.2272 | 1.7285 | 1.9081 |
| simd8 | 32 | 0.1888 | 0.2252 | 0.8337 | 0.9913 |
| scalar_slice | 32 | 0.1958 | 0.2156 | 0.9033 | 0.9464 |
| xyz_packed | 32 | 1.9946 | 2.8090 | 1.7997 | 1.8624 |
| explicit_columns | 32 | 2.0442 | 2.2166 | 1.5101 | 1.6130 |
| vec4_factory | 4 | 0.2483 | 0.2454 | 18.3479 | 7.2843 |
| factory_inline_control | 4 | 0.2647 | 0.2552 | 0.1339 | 0.1363 |

## 1. Retorno de vec4: maior prioridade

O LLVM emitido para `factory(a,b): vec<f32,4>` contém `tn_alloc(16,16)`. No Assembly, a função `tn_f135` chama `tn_alloc`, calcula o vetor, grava o bloco e chama `tn_dealloc` antes de retornar o resultado. Não é uma hipótese baseada no tempo: os contadores confirmam uma alocação por chamada.

No teste grande, **262.144 alocações** na fábrica versus **zero** escrevendo no destino ou usando a expressão inline, em ambos os perfis e modos de runtime. No-GC libera 262.144 blocos no caso original e zero nos controles. A memória é um temporário de valor; não há recurso proprietário no `vec4`.

A alternativa de fonte já aceita pela linguagem é:

```tn
function factory_into(write out: vec<f32,4>, a: vec<f32,4>, b: vec<f32,4>): void {
    out = a * 0.5 + b;
}
// Dentro do laço:
factory_into(write dst[i], xs[i], ys[i]);
```

Medida pareada após todos os builds, com o mesmo corpo e verificação:

| Perfil/tamanho | GC fábrica | GC destino | GC inline | no-GC fábrica | no-GC destino | no-GC inline |
|---|---:|---:|---:|---:|---:|---:|
| generic_cache | 0.7476 | 0.0073 | 0.0074 | 0.4124 | 0.0074 | 0.0074 |
| generic_stream | 20.4740 | 0.2085 | 0.1961 | 7.1896 | 0.1966 | 0.2027 |
| native_cache | 0.7163 | 0.0073 | 0.0073 | 0.4034 | 0.0073 | 0.0073 |
| native_stream | 19.0193 | 0.1464 | 0.1604 | 7.4008 | 0.1562 | 0.1558 |

**Aplicação proposta:** uma nova etapa pequena da Phase 15 para valores nativos Copy/pointer-free, começando por `vec4` retornado por valor e conservando os fences de endereço/captura/pinning/tamanho. Exige CHANGELOG e revisão normativa: a seção 5.1a exclui vetores explicitamente, e a exceção rev 6 cobre arrays fixos, não todos os valores Copy. Preservar ABI, flags e pontos de Drop. Testar retorno aninhado, managed, endereço e comparação O0/O2.

Isso é independente de return slots para owners/I4 e de liberação física/I3. Não se deve tratar Array/string/view como vetor puro só para remover o temporário. A versão com `write` acima é uma solução de fonte medida, sem mudar o compilador.

## 2. Guards SIMD visíveis ao LLVM

O backend emite uma chamada externa `tn_bounds_check_range` para cada load/store SIMD. Há três chamadas por bloco (duas cargas e uma escrita); o runtime é compilado em objeto separado, sem LTO. O Assembly mantém essas chamadas nos laços, inclusive com o prefixo vetorial e a cauda claramente limitados.

Experimento isolado: substituir somente os seis call sites emitidos por um helper LLVM interno `alwaysinline`, com índice/count/len não negativos e comparação por diferença sem overflow. A falha continua chamando o diagnóstico original com argumentos constantes que garantem abort. Runtime, CPU, FP e SLP são os mesmos no **stock relink** e no **inline relink**. Nenhum flag de segurança é removido do compilador.

| Caso, N=65536/R=32 | GC stock relink | GC guard inline | no-GC stock relink | no-GC guard inline |
|---|---:|---:|---:|---:|
| simd4 | 1.6419 | 0.5689 | 1.9309 | 0.5536 |
| simd8 | 0.8789 | 0.3086 | 1.0299 | 0.3467 |
| scalar_slice | 0.9534 | 0.9926 | 0.9163 | 0.9305 |

O caso escalar é o controle: não chama esse range guard e não recebe o mesmo ganho. O Assembly modificado conserva uma chamada fria ao diagnóstico, enquanto os seis call sites quentes originais desaparecem. Ainda há diferença para os intrinsics C/Rust; não se atribui todo o custo restante a bounds checks.

O helper aceita quatro casos válidos, inclusive intervalos vazios; rejeita índice/count/len negativos, fim ultrapassado e soma que excederia int64. Seis execuções inválidas abortam sem executar acesso inválido à memória. Desabilitar o branch faz o teste detectar aceitação incorreta. Os 108 testes de campos/bordas também passam.

**Aplicação proposta:** emitir o guard equivalente diretamente no LLVM e reutilizá-lo em loads/stores, preservando a ordem de avaliação e o comportamento de trap. Só depois adicionar prova de faixa/hoisting para remover comparações redundantes. A implementação real exigirá testes negativos da linguagem, incluindo caudas, índices negativos e overflow; este binário experimental não substitui os gates do compilador.

## 3. Matriz e vetores: investigar o lowering

No perfil native grande, `mat4 * vec4` custa 2,1283 ms em TN no-GC; a soma explícita das quatro colunas custa 1,6130 ms, cerca de 24% menos. Ambos percorrem os mesmos valores e usam uma chamada opaca para 64 B de coeficientes por rodada. No modo GC, 2,0900 → 1,5101 ms. Isso justifica investigar extração de colunas e a representação LLVM da matriz; ainda não identifica sozinho qual instrução causa a diferença.

Antes de alterar: comparar mat3/mat4 e f32/f64, matriz constante versus dinâmica, matrizes reutilizadas e arrays de matrizes. Manter o layout congelado e a ordem estrita das somas. Não ligar FMA/reassociação silenciosamente para obter o ganho. A forma explícita é uma alternativa de fonte validada neste caso.

Os tipos nativos mostram valor: vec4 direto, dot ordenado e matemática de colunas têm bons resultados frente a C/Rust neste workload. O gargalo do retorno é a política de armazenamento do temporário; ele não invalida o lowering das operações vetoriais em si.

## 4. Auto-vetorização e densidade de armazenamento

`mir_loops::vectorize_legal` ainda rejeita qualquer store como efeito. O dump dos laços de slices mostra `Skip`; a Phase 34 permanece Partial por isso. A checagem ainda não usa alias/access para liberar stores independentes. Além disso, o link desliga SLP globalmente porque ele não obedece ao verdict por laço.

**Próxima prova útil:** três slices de bases comprovadamente distintas, acesso afim de stride 1, laço sem calls/Drop/atomics/capturas, limites provados e operações FP independentes por elemento. Manter fallback escalar quando a prova falhar, e preservar a ordem de traps dos inteiros. Validar aliases sobrepostos/loop-carried negativos antes de liberar o caso positivo. Não se recomenda ligar SLP ou marcar todo ponteiro como noalias.

A economia de layout sozinha não ganhou neste conjunto: XYZ compacto usa 25% menos armazenamento que os buffers de vec3, mas foi mais lento em TN native grande (1,8624 versus 1,3356 ms, no-GC). A forma compacta gera operações escalares e não recebe SLP. Use essa distinção para selecionar layout por acesso/banda, sem mudar o ABI de vec3 ou prometer que packing sempre acelera.

## Limites e reprodução

Resultados de uma máquina Windows x64 e uma distribuição finita de dados. As rodadas pequenas incluem custo de barreiras; p95/min/max estão nos JSONs. C/Rust usam intrinsics e layouts manuais, não todas as bibliotecas possíveis. Não há medições ARM, console, energia, escalabilidade multithread ou tráfego real de DRAM. Não foi medido um ECS completo nesta etapa.

O ledger foi reverificado no compilador commitado: OPEN=2 (A41-15, A54-19), DRIFT=0, REGRESSION=0, ok=206. Nenhum gap foi fechado por esses experimentos. A repetição genérica e o problema de loans de coleções continuam separados.

```powershell
python projects/performance/native_data/run.py --tn reports/native-data/tn.exe
python projects/performance/native_data/returns_probe.py
python projects/performance/native_data/bounds_probe.py
python projects/performance/native_data/verify_large_counts.py
python projects/performance/native_data/report.py
```

É necessário um build de driver em `target/final-gates` para extrair o runtime no experimento bounds. As fontes/compilador/binários/IR/Assembly são conferidos por hashes; os resultados brutos ficam em `target/{final,returns,bounds}` e os logs em `reports/native-data`. As fontes novas podem ser versionadas sem incluir esses binários.
