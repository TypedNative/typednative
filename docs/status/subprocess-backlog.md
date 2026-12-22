# Fase 51 — otimizações de subprocessos

Pendências da [rev 88, §2.50](../plans/phase-51-os-filesystem-process-library.md).
A implementação atual continua disponível. Priorizar conforme medições.

## Espera da captura assíncrona

Nas capturas assíncronas, o executor observa os pipes e o encerramento
dos filhos no [Windows](pipeline-flow.md#windows-com-espera-direta-pelos-processos)
e no [Linux](pipeline-flow.md#linux-com-pidfd). O Linux também usa
`pidfd` na espera assíncrona de um filho individual. A espera adaptativa
continua atendendo recursos sem notificação e grupos com mais de 32
registros por captura. Prazo e cancelamento permanecem independentes.

A [coleta após cancelamento](pipeline-flow.md#cancelamento-compartilhado-no-linux)
agora permite ao executor sinalizar outras capturas antes de aguardar a
saída dos filhos. A limpeza mantém a propriedade dos processos até a coleta.

## Regressão sem pidfd

O [preparador](../../scripts/test_process_linux.py) habilita a injeção
de falhas somente para `os_pipeline`. O [executor](../../scripts/process_linux/run.sh)
reutiliza cada binário na execução normal e na execução com
`TN_OS_FAULT_PIDFD=1`. A segunda simula a indisponibilidade de
`pidfd_open` e exige confirmação do próprio caminho de espera do pipeline.
O runtime de produção não contém o controle nem o marcador.

No Linux via QEMU com glibc 2.39, passaram as oito execuções de
`os_pipeline` com GC e sem GC em `-O0` e `-O2`. O teste verifica saída
parcial, limites, prazo, cancelamento compartilhado e coleta dos filhos.
Um controle negativo sem injeção na segunda execução falhou como esperado
por ausência do marcador. No Windows passaram os quatro perfis do mesmo
programa com os mecanismos nativos de espera.

## P1 — espera e prontidão

- Repetir `bench_pipeline_flow.py --pidfd` em hardware Linux nativo.
  Comparar CPU em rajadas, latência de cancelamento e tempo até a
  entrega da captura sob carga com os resultados da VM.

## P2 — criação e memória

- Medir o custo de criar e juntar um worker por lançamento, avaliar um
  pool limitado e manter a propriedade dos handles quando a tarefa é
  abandonada durante a criação nativa.
- Avaliar reaproveitamento do buffer de 32 KiB e das estruturas de espera.
  Avaliar o custo dos três buffers nativos adicionais de 32 KiB no Windows.
  Comparar alocações, pico de memória e latência de comandos curtos.
- Medir separadamente o tempo de criação nativa e o de coleta forçada
  após timeout. Ambos podem ultrapassar o prazo da operação.

## Critérios de aceitação

Repetir os testes de os_process, os_pipe e os_signal com GC e sem GC no
Windows e no Linux. Incluir consumidor lento, escrita simultânea nos dois
streams, falha intermediária, saída antecipada e cancelamento em carga.
Confirmar o conteúdo parcial, o limite da captura e a ausência de filhos,
handles ou descritores remanescentes.
