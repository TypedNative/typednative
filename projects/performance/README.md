# TypedNative × C × Rust: suíte de desempenho

> As tabelas originais preservam a baseline anterior à Phase 15 rev 6.
> A eliminação medida dos temporários de arrays fixos está em
> [allocation_growth/IMPLEMENTATION.md](allocation_growth/IMPLEMENTATION.md).
> A investigação posterior de `vec`, `mat` e SIMD está em
> [native_data/RESULTS.md](native_data/RESULTS.md).
> A continuação sobre provas de alias e auto-vetorização, incluindo o bloqueador
> de correção A34-15, está em [autovec/RESULTS.md](autovec/RESULTS.md).
> A correção posterior de A34-15 e a implementação das provas limitadas no MIR
> são medidas em [autovec_mir/RESULTS.md](autovec_mir/RESULTS.md); entrega em
> [autovec-mir-delivery.md](../../docs/status/autovec-mir-delivery.md).
> A implementação seguinte (retornos nativos sem temporários, guards SIMD e
> famílias adicionais no MIR) tem comparação antes/depois em
> [optimization_1_4/RESULTS.md](optimization_1_4/RESULTS.md) e entrega em
> [optimization-1-4-delivery.md](../../docs/status/optimization-1-4-delivery.md).
> Alocadores locais no-GC e o remap nativo com limiar medido: resultados em
> [local_allocators/RESULTS.md](local_allocators/RESULTS.md), entrega em
> [no-gc-allocators-delivery.md](../../docs/status/no-gc-allocators-delivery.md).

Projeto local em `projects/performance`, na worktree `borrow-safety-no-gc`.
Usa Python padrão, clang, rustc e o compilador TypedNative existente. Não modifica
o compilador, runtime nem os projetos anteriores. As fontes e os relatórios deste
projeto foram versionados em `be60071d`; binários, logs e dados brutos em `target/`
continuam ignorados pelo Git.

## Cobertura

São **50 configurações** de seis grupos:

| Grupo | Casos |
|---|---|
| Arrays | Soma por acesso ao container/Slice, atualização por container/Slice e filtro; 1 mil, 1 milhão e 10 milhões de elementos |
| Structs | 16, 64, 256 e 1.024 bytes; retorno direto, opcional e Result; cópia, atualização e escrita |
| Crescimento | Elementos de 8/64 bytes; sem reserva, reserva exata e reserva insuficiente |
| Alocação | Muitos buffers pequenos/poucos grandes, criação e descarte repetidos; grafo com referências e sobrevivência 0/50/100% |
| Parsing | Números CSV sobre bytes, checksum ou armazenamento dos números |
| ECS | Inserção, consulta, atualização e criação/descarte; políticas sem reserva/exata nas três linguagens |

Os testes de I4 comparam uma fábrica que retorna um registro proprietário com
preenchimento de armazenamento do chamador. Apenas o payload é exposto à barreira:
o endereço do registro não escapa. São testes do comportamento atual, não uma
implementação de I3/I4. O diagnóstico adicional separa os blocos pequenos dos
buffers e verifica o ponto de alocação da fábrica no LLVM IR.

O grafo usa classes no TypedNative e só roda com GC; o executor verifica que
`--no-gc` rejeita esse programa com E2004. C usa destruição explícita, Rust usa
Box/Vec. As estruturas não têm ciclos. Essa comparação inclui estratégias
diferentes de recuperação de memória e não mede apenas código gerado.

## Executar

Na raiz desta worktree (troque `--tn` se o executável estiver em outro lugar):

```powershell
python projects/performance/run.py --list
python projects/performance/run.py --self-test
python projects/performance/controls.py
python projects/performance/run.py --quick --repeat 3 --out projects/performance/target/smoke
python projects/performance/run.py --repeat 21 --out projects/performance/target/generic
python projects/performance/run.py --profile native --repeat 21 --out projects/performance/target/native
python projects/performance/diagnose.py
```

O padrão `--tn` aponta para `reports/ecs-implementation/tn-final.exe`, o binário
verificado nesta sessão. Para reproduzir em outro checkout:

```powershell
cargo build -p driver
python projects/performance/run.py --tn target/debug/tn.exe --out projects/performance/target/generic
python projects/performance/diagnose.py --tn target/debug/tn.exe --cargo-target target
```

`--verify-only` executa apenas compilação e correção; `--skip-build` reutiliza
binários somente se os hashes das fontes, compilador e perfil ainda coincidirem.
`--cases` aceita nomes exatos separados por vírgula. `--quick` reduz o tamanho
dos casos para smoke testing; não use seus números como resultados principais.

O observador `diagnose.py` é específico de Windows e de um único mutator. Ele
reaproveita o instrumentador existente em `scripts/bench_ecs_memory.py`, compila
cópias isoladas do runtime e falha se os pontos de instrumentação mudarem.
Execute as ferramentas **sequencialmente**; não rode builds ou outros benchmarks
durante as medições. Os executores não controlam processos externos ao projeto.

## Validação e método

- O cálculo esperado é independente em Python. As formas equivalentes usam os
  mesmos dados determinísticos, populações, número de passes e política de reserva.
- Casos de borda com 0, 1 e 17 elementos rodam em O0 e O2, com e sem GC onde
  suportado. As versões instrumentadas também são verificadas.
- Registros grandes verificam **cada campo** após a medição. Atualizações de
  arrays/ECS verificam cada elemento. O parser verifica os valores e delimitadores.
- Há controles negativos para resultado incorreto, entrada inválida e permutação
  de campos que preserva a soma. O último está em `target/negative/`.
- O perfil `generic` usa O2 nas três linguagens, CPU genérica e sem LTO. O perfil
  `native` usa CPU nativa, O3 em C/Rust e o máximo disponível O2 no TypedNative.
  São comparações separadas, identificadas no JSON.
- Rust mantém overflow checks; TypedNative mantém sua aritmética verificada.
  Os dados de C são limitados para não produzir overflow. A verificação manual
  do parser em C evita overflow do acumulador.
- Barreira externa comum, compilada separadamente e sem LTO. Nenhuma chamada
  extra de barreira por elemento nos loops aritméticos.
- Tempos principais são de executáveis **sem contadores de alocação**. Duas
  execuções de aquecimento precedem 21 amostras por variante, em ordem intercalada
  determinística. Publicam-se mediana, p95, mínimo e máximo.
- Contadores rodam em outros processos depois da rodada de tempos. C/Rust contam
  realloc bem-sucedido como alocação e liberação lógicas; isso não significa dois
  malloc/free físicos. TypedNative expõe os contadores do seu runtime. Blocos de
  tamanho zero também podem ter políticas diferentes. Não deduza vazamento a
  partir de um contador isolado nem compare todos os contadores como se tivessem
  exatamente o mesmo domínio.
- RSS é o pico do processo inteiro, incluindo setup e runtime. C usa malloc,
  Rust usa System e TypedNative usa o allocator do runtime; o backend de alocação
  não é forçado a ser idêntico. O teste de crescimento inclui esse custo real.
- Latência dos ciclos do grafo não é pausa de GC. O observador separado mede
  coleções síncronas, fases, bytes e durações individuais; seus tempos sofrem
  perturbação e não entram na tabela principal. Histogramas cobrem o processo
  inteiro; bucket 1025 agrupa todos os payloads maiores que 1.024 bytes.

## Arquivos e resultados

`CONTRACT.md` define os algoritmos. `bench.c`/`bench.rs` são fontes independentes;
`generate_tn.py` gera `bench.tn`/`graph.tn` a partir de larguras concretas e dos
kernels legíveis. `run.py` compila, verifica e mede; `diagnose.py` observa o runtime.

Cada saída contém `binaries.json` com hashes, logs de build, `verification.json`,
`results.json` com amostras brutas e `RESULTS.md`. A síntese desta execução fica
em `RESULTS.md` ao lado deste README.

## Falha encontrada durante a preparação

Uma forma anterior retornava diretamente `Array<usize>` de uma consulta sobre
World e falhou com erro de heap no TypedNative sem GC, inclusive na borda vazia.
O executável com GC completava essa borda. A forma final usa um registro
proprietário `Plan` e pares tipados, com validação de bordas nas quatro variantes.
Isso não é uma correção do compilador. A causa ainda não foi isolada nem se
atribuiu a falha a uma mudança específica.

A fonte anterior está em `repros/raw_array_return.tn`; a evidência preliminar
está em `target/identify.log` e no primeiro `target/smoke.log` (este último pode
ser substituído por outra execução). O repro não roda automaticamente. Não
atribua seus encerramentos a desempenho e não anuncie fechamento de gap.


A primeira rodada exploratória em `target/generic/` não é a comparação final:
C ainda não tinha as verificações de overflow dos payloads, e TN inicializava um
registro antes de sobrescrevê-lo. A versão final usa inicialização definida por
ramo e aritmética verificada em C; seus artefatos ficam em `target/generic_final/`
e `target/native_final/`. Os controles reproduzíveis agora estão em `controls.py`
e `target/controls/`, incluindo overflow de soma/multiplicação C e a permutação
que preserva o checksum.


### Como interpretar os grupos

Os casos de structs incluem cópia/atualização e leitura completa para checksum;
não isolam exclusivamente a ABI da chamada. A verificação campo a campo adicional
ocorre depois do cronômetro. O grupo de crescimento inclui construir os valores:
a forma TN `makeW` retorna um registro contendo array fixo. O LLVM IR da baseline aloca
um temporário nessa fábrica. Portanto, seus números não devem ser atribuídos
inteiramente ao allocator de buffers. Essa diferença também é uma oportunidade
medida de eliminação de alocações de temporários (I4). Os contadores separados
permitem distinguir esse caso dos loops de registros grandes sem alocações.

O layout dos elementos escalares/registros e dos pares ECS coincide em largura,
mas os handles de containers são próprios de cada linguagem. Array TN, Vec Rust
e o Buffer C não têm o mesmo tamanho de metadados. A suíte compara APIs nativas
com trabalho lógico equivalente; não afirma que todos os objetos do processo
tenham representação binária idêntica.


O C usa um Buffer genérico com tamanho de elemento em runtime; os elementos dos
kernels de structs são tipos concretos. Rust/TN usam containers monomorfizados.
Assim, diferenças no ECS também podem refletir especialização do container,
inlining e allocator. A suíte não afirma representar a melhor implementação
manual possível de cada linguagem, e não produz uma classificação universal.


Estudo adicional: [crescimento de alocações, causa e soluções medidas](allocation_growth/ANALYSIS.md).

Continuação: [churn no ECS real e decisão sobre pool](ecs_churn/README.md),
com domínios de alocação separados e auditoria de todos os campos. O trabalho de
retornos de owners segue a [etapa I4 separada](../../docs/design/owned-return-slots-research.md).
O [experimento de retornos de owners](owner_returns/RESULTS.md) separa a redução
comprovada de alocações do resultado de tempo ainda inconclusivo; mantém as
regressões de `--no-gc`, inclusive nos controles.

Investigação posterior: [isolamento da regressão de owners](owner_isolation/RESULTS.md),
com quatro variantes, provas de layout, controle da preparação e medição em lote.
A rodada inicial desfavorável permanece preservada; a comparação corrigida
confirma ganhos nas factories pequenas, com limites explícitos para outros casos.


Integração de owners: [revisão de integração](../../docs/status/owner-integration-delivery.md).


Cópias remanescentes de owners: [resultados e protótipos de destino](owner_copies/RESULTS.md).

Otimização geral do compilador: [efeitos, checks e loops com helpers](general_call_optimizations/README.md),
com o mesmo código fonte antes/depois, auditoria independente em C e custo de compilação separado.

Materialização nativa e destinos de agregados: [estudo geral do compilador](native_materialization/README.md),
com medições GC/noGC, rodada inicial desfavorável preservada e custo de emissão separado.

Chamadas pequenas: [internalização delimitada](small_calls/RESULTS.md), com redução de código,
GC/noGC, controles de código idêntico e custo de emissão; sem ganho consistente de execução.
