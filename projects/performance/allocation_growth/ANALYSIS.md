# Crescimento de alocações: causa, soluções e medições

> Registro da análise anterior à implementação. A comparação do compilador com
> Phase 15 rev 6 e a investigação isolada de remap são registradas em
> [IMPLEMENTATION.md](IMPLEMENTATION.md). As medições abaixo preservam a baseline.

Análise de 2026-11-25, na worktree `codex/borrow-safety-no-gc`. Não houve alteração
do compilador, runtime, biblioteca padrão ou de regras normativas nesta etapa.

O custo principal deste workload é **um temporário de array fixo alocado por
registro**, além do crescimento do buffer. Reserva exata resolve a segunda
parte, mas não a primeira. Construções equivalentes já expressáveis em TN
eliminam os temporários nesta versão do compilador.

## 1. Decomposição exata

Workload: N=20.000 registros, R=8 rodadas, registros de 8 ou 64 bytes.
Cada rodada constrói e destrói seu buffer. Os números abaixo são blocos lógicos
contados pelo runtime, não quantidade de malloc internos de toda a aplicação.

| Política | Capacidade inicial | Temporários | Buffers TN | Total original TN | Total sem temporários TN | C/Rust |
|---|---:|---:|---:|---:|---:|---:|
| Sem reserva | 0 | 160.000 | 120 | 160.120 | 120 | 112 |
| Reserva exata | 20.000 | 160.000 | 8 | 160.008 | 8 | 8 |
| Reserva insuficiente | 2.500 | 160.000 | 32 | 160.032 | 32 | 32 |

A diferença 120 versus 112 no caso sem reserva vem da construção vazia: Array TN
aloca um bloco real de tamanho lógico zero (payload físico mínimo de 1 byte);
C/Rust não alocam armazenamento para a capacidade inicial zero nesses programas.
Não se trata de um vazamento.

O modelo é **A = R × (N + B)** na fábrica original e **A = R × B** nas variantes
sem temporário, onde B é o número de blocos do buffer por rodada. B vale 15,
1 ou 4 nas políticas acima. A verificação percorreu N=0,1,4,5,17,1.000,5.000,20.000.
Com reserva exata e uma rodada, o retorno nomeado cresce de N+1 alocações;
as quatro alternativas ficam em uma alocação. O trabalho de preencher/copiar N
valores continua linear: a redução de complexidade é nas **chamadas ao allocator**,
não uma transformação de todo o algoritmo em tempo constante.

### Crescimento geométrico do buffer, isolado

O crescimento escolhe max(capacidade,4) e dobra até acomodar a inserção.

| Política | Capacidades por rodada | Capacidade final | Elementos realocados no modelo |
|---|---|---:|---:|
| Sem reserva | 0 → 4 → 8 → … → 32.768 | 32.768 | 32.764 |
| Exata | 20.000 | 20.000 | 0 |
| Insuficiente | 2.500 → 5.000 → 10.000 → 20.000 | 20.000 | 17.500 |

A última coluna deriva da política de crescimento e do caminho atual de cópia;
não é um contador de instruções de memória executadas. No TN atual, resize do
SystemAllocator recusa e remap aloca/copia/libera, em vez de aproveitar crescimento
nativo in-place. O allocator padrão com GC também recusa resize/remap do bloco
com cabeçalho gerenciado.

O buffer sem reserva termina com 63,84% mais capacidade que o necessário neste N.
Depois de eliminar temporários, os bytes de payload solicitados cumulativamente
para registros de 64 bytes caem de **33.552.392 para 10.240.000** ao reservar
exatamente. São bytes de tráfego de alocação, não memória simultaneamente viva.

## 2. Causa no compilador e na especificação

A forma original declara um array local, preenche e retorna um registro que o
contém:

```tn
struct Row { words: [u64; 8], }
function make(i: usize): Row {
    let words: [u64; 8] = [0,0,0,0,0,0,0,0];
    // Preenche words.
    return Row(words);
}
```

O escape analysis propaga o retorno do agregado ao local words. O relatório
`--explain-memory` registra `[u64; 8]`, `heap`, `owned`, com a razão
`retained by an escaping aggregate`. O IR de named8 contém
`call ptr @tn_alloc(i64 64, i64 8)`; named1 contém a alocação de 8 bytes.
As funções literal, fill e scalar não contêm essa alocação direta, e as contagens
medidas confirmam sua ausência no caminho de trabalho.

Isso acompanha a regra congelada atual. **Não é uma regressão demonstrada nem
um simples erro de configuração do LLVM**:

- [Phase 15 §5.1a](../../../docs/plans/phase-15-storage-analysis.md#L118) exclui explicitamente arrays da exceção plain Copy.
- [is_plain_copy](../../../crates/analyses/src/mir_storage.rs#L383) não admite TyKind::Array.
- [Teste existente](../../../crates/analyses/src/mir_storage.rs#L679) exige Heap para um struct retornado contendo `[i32;2]`.
- [Aplicação da decisão](../../../crates/analyses/src/mir_storage.rs#L239) preserva managed, tracing, captura e limite de frame antes da exceção Copy.

Copyable não é sinônimo de plain Copy nesta regra. O array fixo é inline no
registro, mas o array local separado ainda recebe promoção conservadora.
Na forma literal, o lowering usa temporários anônimos, e nesta versão não
materializa o mesmo bloco promovido. O custo depender de uma variável local
intermediária é uma limitação de ergonomia/performance a resolver na regra de
armazenamento, não algo que a aplicação deva esconder indefinidamente.

## 3. Soluções já testadas, sem mudar a linguagem

Foram comparadas cinco formas, preservando os valores de cada registro:

1. **named_return:** fábrica original, array local nomeado e preenchido em loop.
2. **literal_return:** mesma API de retorno, construção direta do literal.
3. **inline_push:** construção diretamente no argumento de push.
4. **fill_reuse:** um registro do chamador por rodada; helper write preenche seus
   campos, e push copia o valor em cada inserção. Verificações garantem que os
   registros anteriores preservam seus próprios valores.
5. **scalar_return:** campos escalares em vez de array fixo. É controle de
   representação/predicado, não substituição geral para APIs indexadas.

A alternativa de menor mudança quando os elementos são expressáveis diretamente:

```tn
function make(i: usize): Row {
    let v = z(i % 251);
    return Row([v,v,v,v,v,v,v,v]);
}
```

Quando a inicialização exige um loop, a alternativa geral testada é preencher
armazenamento do chamador e reutilizar esse registro dentro da construção:

```tn
let row = Row([0,0,0,0,0,0,0,0]);
while (i < n) {
    fill(write row, z(i % 251));
    rows.push(row); // Cópia do registro inline, não uma view do mesmo row.
    i = i + 1;
}
```

São soluções específicas para os registros Copyable sem recursos desta prova.
Não generalizar a cópia/reutilização para valores com Drop, views ou endereço
fixo, e não introduzir clone implícito. Reutilização do próprio buffer entre
rodadas também é opção para aplicações com esse ciclo de vida, mas muda o
workload de criar/destruir; não foi medida como se fosse a mesma operação.

### Tempos pareados: reserva exata, 8 × 20.000 registros

Milissegundos por workload, O2 genérico, mediana de 21 execuções após dois
warmups. As quatro alternativas eliminam 160.000 temporários; permanecem 8 buffers.
Tempos stock e contadores foram medidos em processos separados.

| Registro | Forma | GC ms | Sem GC ms | Alocações TN |
|---|---|---:|---:|---:|
| 8 bytes | Array local retornado | 17.148 | 4.391 | 160,008 |
| 8 bytes | Literal retornado | 0.473 | 0.257 | 8 |
| 8 bytes | Construção no push | 0.512 | 0.263 | 8 |
| 8 bytes | Preencher registro reutilizado | 0.454 | 0.235 | 8 |
| 8 bytes | Controle: campos escalares | 0.457 | 0.222 | 8 |
| 64 bytes | Array local retornado | 25.248 | 6.320 | 160,008 |
| 64 bytes | Literal retornado | 2.057 | 2.106 | 8 |
| 64 bytes | Construção no push | 2.013 | 2.075 | 8 |
| 64 bytes | Preencher registro reutilizado | 1.981 | 2.147 | 8 |
| 64 bytes | Controle: campos escalares | 2.010 | 2.054 | 8 |

Para registros de 64 bytes, construção no push reduz **25,248 → 2,013 ms com GC
(92,0%)** e **6,320 → 2,075 ms sem GC (67,2%)**. Literal retornado e preenchimento
pelo chamador alcançam resultados próximos. Não se atribui todo o ganho a uma
única instrução: há menos alocações, metadados, inicializações e temporários/cópias.

Na mesma rodada, C/Rust com reserva exata fizeram 8 alocações e levaram
2,453/1,827 ms para registros de 64 bytes. O controle C usa Buffer genérico;
metadados, especialização e allocators diferem entre as implementações. Os tempos
não estabelecem uma classificação universal de linguagens.

O pico RSS do processo GC caiu de **11,02 para 6,82 MiB** nesse caso. Sem GC ficou
praticamente igual, **5,58 MiB**, embora o número de alocações tenha caído muito:
os temporários eram liberados e o heap podia reutilizar armazenamento. Todas as
alocações/liberações sem GC balancearam. Alocação cumulativa não é memória
simultaneamente viva, e o contador de system_free isolado não mede sweep do GC.

## 4. Confirmação por domínios, bytes e fases do GC

As 72 execuções de um runtime observador independente reconciliam **exatamente**
as fórmulas de blocos e bytes. Buffers são atômicos (payload sem referências);
os temporários de retorno vão por tn_alloc e não pela fachada de Array.

| Registro | Forma/capacidade | Blocos | Payload total bytes | Payload de buffers bytes |
|---|---|---:|---:|---:|
| 8 bytes | original/sem reserva | 160,120 | 5,474,056 | 4,194,056 |
| 8 bytes | inline/sem reserva | 120 | 4,194,056 | 4,194,056 |
| 8 bytes | original/exata | 160,008 | 2,560,000 | 1,280,000 |
| 8 bytes | inline/exata | 8 | 1,280,000 | 1,280,000 |
| 8 bytes | original/insuficiente | 160,032 | 3,680,000 | 2,400,000 |
| 8 bytes | inline/insuficiente | 32 | 2,400,000 | 2,400,000 |
| 64 bytes | original/sem reserva | 160,120 | 43,792,392 | 33,552,392 |
| 64 bytes | inline/sem reserva | 120 | 33,552,392 | 33,552,392 |
| 64 bytes | original/exata | 160,008 | 20,480,000 | 10,240,000 |
| 64 bytes | inline/exata | 8 | 10,240,000 | 10,240,000 |
| 64 bytes | original/insuficiente | 160,032 | 29,440,000 | 19,200,000 |
| 64 bytes | inline/insuficiente | 32 | 19,200,000 | 19,200,000 |

Payload não inclui cabeçalho do GC, alinhamento, metadados de malloc, índice do
coletor nem fragmentação. Muitos objetos de 8 bytes custam proporcionalmente
mais metadados que um único buffer grande.

### GC observado, reserva exata

| Registro | Forma | Coleções | Índice ms | Mark ms | Sweep ms | Coleção total ms |
|---|---|---:|---:|---:|---:|---:|
| 8 bytes | Original | 2 | 9.782 | 0.006 | 2.493 | 12.252 |
| 8 bytes | Inline | 1 | 0.001 | 0.001 | 0.038 | 0.040 |
| 64 bytes | Original | 16 | 11.979 | 0.020 | 3.513 | 15.515 |
| 64 bytes | Inline | 8 | 0.003 | 0.005 | 0.237 | 0.246 |

O índice domina o mark neste perfil com muitos blocos pequenos. O resultado
difere do ECS anterior com poucos buffers grandes, no qual sweep era o maior
componente observado. O custo depende do perfil, portanto não se deve investir
em otimizar tracing sem identificar os domínios e as fases relevantes.

São tempos de runtime instrumentado e perturbado; não são subtraídos dos tempos
stock como decomposição exata. Cada coluna é uma mediana independente, portanto
as medianas das fases não precisam somar exatamente a mediana do total.

## 5. Ordem recomendada para aplicação

**Agora, na biblioteca/aplicação:** usar literal retornado/construção direta
quando natural, ou preencher um registro do chamador para inicializações em
loop; reservar a capacidade quando a população é conhecida. Essas duas ações
tratam causas diferentes e combinam-se. Não introduzir raw unchecked, RC,
advance de Drop nem fallback para GC para esconder empréstimos inválidos.

**Primeira mudança de compilador: placement de pequenos arrays fixos copiados
por valor, separado de return slots genéricos.** Proposta inicial conservadora:
arrays concretos de primitivos como os u64 testados, e agregados que os contêm,
Copyable e sem Drop, sem views/handles gerenciados ou endereço sensível, sem
captura/escape de endereço relevante, retornados como valores próprios. Preservar
managed explícito, tracing, captura por closure escapante e limite atual de
64 KiB. Não usar apenas PointerFree como prova de exclusividade/lifetime.
Retornos read/write, places e slices ficam fora; a cópia completa deve estar
concluída antes do fim do frame. Dynamic Array e `[T]` proprietário não se tornam
stack apenas por essa extensão.

Isso requer **CHANGELOG antes da implementação, revisão da Phase 15, atualização
do teste que hoje exige Heap e sincronização da documentação**. Phase 54 define
as propriedades/layout/Drop dos arrays e deve ser conferida para coerência;
não alterar silenciosamente sua semântica. Testes necessários: contagem sem
alocação nos casos positivos, conteúdo após o retorno, variantes condicionais,
N=0, limites de frame, captura, endereço escapante, managed explícito e negativos
com elementos não-Copy, Drop, views e pinning. Manter as regressões I1/I2.

**I4 genérico: construção em destino do chamador para owners.** É outro projeto:
retorno de um Array proprietário envolve recursos, drop flags, inicialização
parcial, cleanup, transferências de campos, aliases, pinned storage e ABI.
Começar por retornos internos de valores próprios e preservar thunks públicos;
não confundir isso com simplesmente guardar um Copy inline na stack.

**Depois: resize/remap nativo do allocator.** Só investigar após remover os
160 mil temporários e aplicar reserva. O runtime hoje sempre recusa resize;
o remap de sistema faz malloc/copy/free. Um caminho nativo pode reduzir cópias
quando N é desconhecido, mas precisa preservar alinhamento, ponteiro base real,
proveniência/layout, o bloco antigo em falha e referências válidas. Não passar
o payload alinhado diretamente para realloc: ele não é o ponteiro retornado
por malloc. Ganho ainda não medido; exige protótipo com crescimento/shrink,
alinhamentos, OOM e testes de move glue e concorrência aplicáveis.

**Por último neste workload: representação vazia sem alocação.** Removeria 8
blocos por workload sem reserva (120 → 112 após eliminar temporários), não os
160 mil blocos principais. Exige ajuste do contrato de allocator/drop para
sentinelas e alinhamento. Não tratar o bloco vazio atual como vazamento.

**I3 não substitui esses passos.** No-GC já continua fazendo as mesmas alocações
na fábrica original: o problema nasce antes da escolha de recuperação. Roteamento
explícito de buffers para SystemAllocator não elimina automaticamente os
temporários de tn_alloc do compilador. Free automático geral continua dependendo
de prova de aliases; A41-15 segue aberto, e registros externos com referências
GC exigem protocolo de tracing/publicação/STW. A melhoria de stack-copy deste
caso deve permanecer separada desse risco.

## 6. Reprodução e evidência

```powershell
python projects/performance/allocation_growth/study.py --repeat 21
python projects/performance/allocation_growth/observe.py
python projects/performance/allocation_growth/controls.py
```

Pré-requisitos: a suíte pai compilada em target/generic_final e o observador
pai em target/diagnostics. O README pai explica como reconstruí-los. `--tn`
permite escolher outro compilador; `--skip-build` verifica hashes. As assertivas
do modelo da fábrica nomeada descrevem a versão medida, não uma obrigação de
manter alocações indesejadas numa futura revisão da linguagem.

- 1.512 amostras stock: 6 workloads × 12 variantes/referências × 21 execuções.
- 216 observações públicas de contadores, em processos separados.
- 960 verificações completas de valores e contagens, O0/O2 e GC/no-GC,
  variando 8 tamanhos de N e três políticas de capacidade.
- 72 observações de runtime reconciliam domínios, histogramas e bytes esperados.
- Controle negativo permuta duas linhas preservando o checksum, e falha na
  verificação campo a campo. A fonte normal não é modificada.
- Hashes do compilador, fontes e executáveis foram conferidos; sem builds ou
  probes concorrentes na rodada final de tempos.
- Ledger revalidado nesta sessão: OPEN=1 (A41-15), DRIFT=0, REGRESSION=0,
  ok=206; exit 0 registrado em target/gap-revalidation.exit.

Arquivos: variants.tn (fontes concretas), study.py, observe.py, controls.py,
memory.log, target/results.json, observations.json, verification.json,
ir_allocations.json, ir_*.txt e negative_control.json. Resultados são de Windows,
um mutator, CPU genérica O2; não se reivindica validação Linux/macOS/concorrência
nem implementação de otimizações no compilador.

## Registro ENG-6.1

```yaml
spec_ref: "Phase 15 rev 5, Phase 16 rev 15, Phase 54 rev 18 e Phase 50 rev 111, frozen; análise e propostas, sem alterar regras."
files_changed:
  - path: "projects/performance/allocation_growth/"
    why: "Isolar temporários de crescimento, testar soluções de fonte, observar domínios/bytes e registrar análise."
  - path: "projects/performance/README.md; AGENTS.md"
    why: "Ligar o estudo e registrar revalidação desta sessão."
invariants_preserved:
  - "Sem alteração de compilador/runtime/stdlib, ABI, Drop, borrowed returns ou classes."
  - "Os cinco modos produzem os mesmos valores; campos escalares são identificados como controle de representação."
  - "Observadores e contadores não entram na rodada stock. Nenhum commit/merge."
spec_gaps_found: []
tests_added:
  - "960 execuções de borda com campos completos; 1512 amostras stock e 216 observações de contadores."
  - "72 observações validam contagens e bytes, além de controle negativo preservando checksum."
commands_run:
  - cmd: "python projects/performance/allocation_growth/study.py --repeat 21"
    result: "pass"
    note: "Todos os programas finalizaram com sucesso e resultados corretos; hashes e contagens de liberação conferidos."
  - cmd: "python projects/performance/allocation_growth/observe.py; python projects/performance/allocation_growth/controls.py"
    result: "pass"
    note: "Domínios/bytes reconciliados; permutação incorreta é rejeitada."
  - cmd: "python -m py_compile projects/performance/allocation_growth/study.py projects/performance/allocation_growth/observe.py projects/performance/allocation_growth/controls.py"
    result: "pass"
    note: "Fontes Python compilam; fontes TN exercitadas em O0/O2 por LLVM."
  - cmd: "python scripts/reverify_gaps.py --tn reports/ecs-implementation/tn-final.exe"
    result: "pass"
    note: "Exit 0, OPEN=1 DRIFT=0 REGRESSION=0 ok=206."
metrics_exceeded:
  - rule_id: "ENG-3.3"
    value: "verify enumera matriz de seis dimensões em loops aninhados."
    justification: "Enumeração explícita de configurações de benchmark, sem despacho/abstração extra no código medido."
open_risks:
  - "Placement atual acompanha especificação; mudar is_plain_copy requer spec-change."
  - "Não generalizar as soluções Copy para owners com Drop/views ou endereço fixo."
  - "Limitações conhecidas A41-15 e PERF-RAW-RETURN-1 do projeto pai não foram corrigidas."
  - "Medições locais Windows; variabilidade/implementações nativas limitam generalizações."
```
