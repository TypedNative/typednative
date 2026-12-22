# Latência e vazão de pipelines assíncronos

Consulte as comparações de [I/O sobreposto](#windows-com-io-sobreposto),
[saída de processos no Windows](#windows-com-espera-direta-pelos-processos)
[pidfd no Linux](#linux-com-pidfd) e
[cancelamento compartilhado](#cancelamento-compartilhado-no-linux).

Base `fc4b66ce`, LLVM `-O2 --no-gc`. A [fixture](../../scripts/bench_pipeline_flow.tn)
usa `Pipeline.output_async` com um filho por pipeline. O
[auxiliar C](../../scripts/bench_pipeline_flow.c) intercepta a leitura e
a espera somente no executável de medição. Os dois caminhos compartilham
esse executável e a mesma instrumentação.

- **Temporizador** chama `tn_os_ready_task(0, 0, ...)` como em `ad2c3cf7`,
  com espera de 1 ms. A comparação isola a estratégia de espera.
- **Adaptativa** usa `tn_os_pipeline_task` com 1 a 16 ms e, no Linux,
  prontidão dos descritores. O primeiro progresso restaura a espera curta.

## Método

Cada par alterna a ordem em relação ao anterior. Os filhos aguardam um
instante comum, com pelo menos 200 ms ociosos antes da primeira escrita.
O pai verifica quantos lançamentos terminaram antes da janela de medição.
A saída inclui um cabeçalho com o relógio monotônico do filho e a posição
do bloco. A latência vai do início da escrita ao retorno da leitura que
contém o primeiro byte, incluindo agendamento e eventuais bloqueios.
A API pública só entrega a captura ao final.

- **Rajadas** de 16 blocos de 4 KiB por filho, com pausas solicitadas de
  95 a 125 ms. Os 15 intervalos após a primeira escrita medem retomadas.
  Os percentis são por bloco, pelo posto mais próximo superior. Filhos
  do mesmo lote compartilham o executor e os tempos são correlacionados.
- **Contínuo** de 2 MiB por filho em blocos de 4 KiB. A taxa agregada em
  MB/s decimais vai da primeira escrita à última leitura com dados. A
  cauda vai dessa leitura até a última captura concluída, incluindo EOF,
  coleta e agendamento. Ambas usam a mediana dos lotes.
- **Cancelamento** solicitado 250 ms após o instante comum. Cada filho
  escreve 4 KiB e permanece vivo. O pai exige o resultado cancelado,
  um status e os 4 KiB parciais. A latência inclui encerramento e coleta.
- **CPU do pai** soma o tempo de CPU e divide pela soma das janelas
  medidas, em porcentagem de um núcleo. A janela começa na primeira
  espera nos 100 ms anteriores à produção e termina na última captura.
  Inclui essa fração ociosa. A resolução de `GetProcessTimes` limita a
  precisão dos lotes curtos. Um zero pode refletir a granularidade.
  O lançamento é a média por filho em cada lote, da submissão até a
  entrega do handle, agregada pela mediana.

## Resultados

Cinco pares por combinação de carga e concorrência em cada sistema.
Há 5, 40 e 160 observações de primeira escrita e de cancelamento por
estratégia, e 75, 600 e 2.400 retomadas. Abaixo de 100 observações, o
p99 é o máximo. A duração dos lotes curtos é sensível à resolução do
temporizador e ao alinhamento entre filhos. Compare estratégias no
mesmo ambiente. A execução em QEMU com quatro vCPUs usa emulação TCG
e serve para verificar o comportamento do Linux. Os valores absolutos
precisam de confirmação em hardware nativo.

### Windows x64

Rajadas em ms, CPU em % e taxa em MB/s, incluindo as pausas.

| Pipelines | Espera | 1º byte p95 | 1º byte p99 | Retomada p50 | p95 | p99 | CPU | MB/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 ms | 0,050 | 0,050 | 0,089 | 16,451 | 18,189 | 0,00 | 0,037 |
| 1 | adaptativa | 18,929 | 18,929 | 13,947 | 16,607 | 31,367 | 0,33 | 0,037 |
| 8 | 1 ms | 15,809 | 15,866 | 0,160 | 16,018 | 19,180 | 0,83 | 0,298 |
| 8 | adaptativa | 16,205 | 16,243 | 12,730 | 17,602 | 26,103 | 0,99 | 0,294 |
| 32 | 1 ms | 1,028 | 1,309 | 0,513 | 2,449 | 3,477 | 24,61 | 1,183 |
| 32 | adaptativa | 22,324 | 27,538 | 1,949 | 20,873 | 26,423 | 4,07 | 1,163 |

Fluxo contínuo e cancelamento. Tempos em ms.

| Pipelines | Espera | Lançamento | MB/s | CPU % | Cauda | Cancel. p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 ms | 9,303 | 748,769 | 0,00 | 13,003 | 6,170 | 6,170 |
| 1 | adaptativa | 9,056 | 115,278 | 0,00 | 13,198 | 6,640 | 6,640 |
| 8 | 1 ms | 28,820 | 805,308 | 15,46 | 11,813 | 19,204 | 28,073 |
| 8 | adaptativa | 56,457 | 281,079 | 19,02 | 12,915 | 12,520 | 13,380 |
| 32 | 1 ms | 30,933 | 924,831 | 47,49 | 9,453 | 50,592 | 59,702 |
| 32 | adaptativa | 38,137 | 783,957 | 43,40 | 10,647 | 45,782 | 59,223 |

Com um filho, a mediana do intervalo entre a primeira e a última leitura
com dados foi de 2,651 ms com o temporizador e 2,541 ms com a espera adaptativa.

### Linux x86-64 em QEMU, Ubuntu 24.04.5 e glibc 2.39

Rajadas em ms, CPU em % e taxa em MB/s, incluindo as pausas.

| Pipelines | Espera | 1º byte p95 | 1º byte p99 | Retomada p50 | p95 | p99 | CPU | MB/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 ms | 4,738 | 4,738 | 1,598 | 2,686 | 4,649 | 4,17 | 0,040 |
| 1 | adaptativa | 0,489 | 0,489 | 0,201 | 1,030 | 1,750 | 2,31 | 0,040 |
| 8 | 1 ms | 10,581 | 12,097 | 1,242 | 4,171 | 6,103 | 15,48 | 0,315 |
| 8 | adaptativa | 1,363 | 2,357 | 0,459 | 3,442 | 4,993 | 9,59 | 0,316 |
| 32 | 1 ms | 10,870 | 14,273 | 1,414 | 6,368 | 11,581 | 84,34 | 1,252 |
| 32 | adaptativa | 6,905 | 7,503 | 2,034 | 7,329 | 13,231 | 47,29 | 1,257 |

Fluxo contínuo e cancelamento. Tempos em ms.

| Pipelines | Espera | Lançamento | MB/s | CPU % | Cauda | Cancel. p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 1 ms | 7,636 | 36,937 | 34,04 | 0,512 | 2,772 | 2,772 |
| 1 | adaptativa | 4,261 | 54,263 | 28,96 | 0,793 | 4,385 | 4,385 |
| 8 | 1 ms | 13,918 | 61,200 | 74,42 | 6,414 | 11,254 | 12,545 |
| 8 | adaptativa | 12,155 | 50,408 | 75,86 | 7,442 | 19,162 | 24,792 |
| 32 | 1 ms | 21,164 | 59,030 | 94,50 | 48,303 | 46,471 | 58,379 |
| 32 | adaptativa | 24,456 | 57,076 | 90,40 | 38,018 | 58,015 | 65,348 |

Com um filho, a mediana do intervalo entre a primeira e a última leitura
com dados foi de 53,755 ms com o temporizador e 38,202 ms com a espera adaptativa.

## Decisão após a primeira comparação

Priorizar um protótipo de I/O sobreposto no Windows. Com 32 pipelines,
a espera adaptativa poupou 20,54 pontos percentuais de um núcleo nas
rajadas, mas o p99 de retomada subiu de 3,477 para 26,423 ms. O p99 de
cancelamento ficou próximo de 60 ms nos dois caminhos. A queda de vazão
do lote contínuo inclui a espera pelo primeiro byte. Com um filho, o
intervalo mediano entre leituras foi semelhante, apesar da diferença de
vazão. O resultado de 2 MiB não estima a vazão de um fluxo longo já ativo.

Comparar o protótipo sob as mesmas cargas e manter a espera atual como
controle. Verificar leitura simultânea de stdout e stderr, EOF, cancelamento
de operações pendentes, validade dos buffers até a conclusão e coleta
de todos os filhos. Confirmar que a latência cai sem recuperar o custo de
CPU da sondagem curta.

No Linux emulado, a espera adaptativa reduziu a CPU em rajadas para
todos os tamanhos. Com 32 filhos, o primeiro byte chegou mais cedo no
p99, mas as retomadas seguintes e o cancelamento ficaram mais lentos.
Repetir em hardware nativo antes de priorizar `pidfd`. A medição de
cauda inclui operações além da coleta do filho.

## Validação da primeira comparação

Foram 90 lotes por sistema. O teste `os_pipeline.tn` passou em Windows
e Linux nos modos com GC e sem GC, em `-O0` e `-O2`. Foram reutilizados
os binários da matriz existente, sem alterações na biblioteca ou no
runtime de produção. Os resultados de desempenho são exclusivos do
perfil `-O2 --no-gc`.

## Reprodução da primeira comparação

Em um host com Clang e o compilador de release configurados, use o
[executor](../../scripts/bench_pipeline_flow.py). No Windows, execute
`./scripts/build-env.ps1` antes. O caminho de saída deve ser exclusivo
do benchmark. O arquivo de amostras deve estar livre.

```sh
python scripts/bench_pipeline_flow.py --build target/test-scratch/flow --tn target/release/tn --runs 5 --save target/test-scratch/flow/samples.txt
python scripts/bench_pipeline_flow.py --read target/test-scratch/flow/samples.txt --runs 5
```

No Windows use `tn.exe`. O build exige que o driver Clang aceite
`CCC_OVERRIDE_OPTIONS`. O processo de compilação recebe
`TN_TEST_OS_FAULTS=1` e `TN_RUNTIME_CACHE=0` para manter os símbolos
instrumentados fora do cache do runtime. Para repetir sem recompilar,
use `--prebuilt PAI FILHO` no lugar de `--build`.

Na VM Linux, use `--shell --runs 5` para gerar `run.sh`, com os binários
Linux do pai e do filho em `/gate/flow-O2-no-gc` e `/gate/child-O0-gc`.
O relatório aceita a saída serial com `--read`. Confirme também o
marcador `TN_VM_EXIT=0`.

## Windows com I/O sobreposto

Base `8548e738` com a implementação de captura assíncrona. A comparação
usa os mesmos 90 lotes, alternando as duas implementações no mesmo
executável recompilado. O controle recria os pipes anônimos com espera
adaptativa. A amostra de referência foi coletada novamente para limitar
o efeito da variação de carga do host.

O processo pai recebe handles sobrepostos para stdin, stdout e stderr.
Cada ponta possui um evento manual, um `OVERLAPPED` e um buffer nativo
de 32 KiB enquanto a ponta estiver aberta. São até 96 KiB adicionais
por captura, ou 3 MiB para 32 capturas simultâneas. A ponta de escrita
fecha após o envio de stdin. Os buffers não retêm referências a arrays
da linguagem. O fechamento cancela operações pendentes e espera a conclusão
antes de liberar a memória. Os filhos herdam somente pontas síncronas.

A conclusão do I/O acorda o executor. O temporizador adaptativo ainda
verifica o término dos processos, inclusive quando descendentes mantêm
pipes abertos. O prazo absoluto e o token permanecem no mesmo grupo de
espera. A captura síncrona continua com pipes anônimos.

As esperas sobre os eventos manuais do pipeline são armadas uma vez por
suspensão. Os eventos permanecem válidos e sinalizados até o executor
remover a espera. Grupos com handles variáveis continuam desarmando
antes de cada sondagem. A primeira versão sobreposta refazia os registros
a cada varredura. Com 32 pipelines, ela usou 16,07% de um núcleo nas
rajadas e teve p99 de retomada de 0,704 ms.

### Comparação com os registros de espera reutilizados

Rajadas em ms, CPU em % e taxa em MB/s, incluindo as pausas.

| Pipelines | Espera | 1º byte p95 | 1º byte p99 | Retomada p50 | p95 | p99 | CPU | MB/s |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | anônima | 16,046 | 16,046 | 0,077 | 16,807 | 31,804 | 0,99 | 0,036 |
| 1 | sobreposta | 0,073 | 0,073 | 0,050 | 0,104 | 0,152 | 0,49 | 0,037 |
| 8 | anônima | 0,211 | 0,219 | 0,172 | 16,466 | 16,921 | 0,33 | 0,293 |
| 8 | sobreposta | 0,451 | 0,471 | 0,135 | 0,357 | 0,420 | 0,49 | 0,295 |
| 32 | anônima | 16,467 | 16,522 | 0,894 | 16,484 | 16,867 | 5,26 | 1,168 |
| 32 | sobreposta | 0,590 | 0,628 | 0,328 | 0,552 | 0,702 | 2,98 | 1,179 |

Fluxo contínuo e cancelamento. Tempos em ms.

| Pipelines | Espera | Lançamento | MB/s | CPU % | Cauda | Cancel. p95 | p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | anônima | 17,904 | 894,308 | 2,97 | 13,945 | 1,128 | 1,128 |
| 1 | sobreposta | 17,814 | 1084,360 | 0,00 | 30,116 | 1,224 | 1,224 |
| 8 | anônima | 24,595 | 1269,242 | 9,98 | 3,079 | 4,504 | 4,803 |
| 8 | sobreposta | 22,655 | 1461,570 | 12,22 | 20,537 | 4,729 | 4,935 |
| 32 | anônima | 26,173 | 1237,392 | 31,29 | 10,972 | 15,264 | 16,002 |
| 32 | sobreposta | 25,753 | 1429,740 | 34,81 | 14,975 | 16,188 | 16,958 |

Com um filho, a mediana do intervalo entre a primeira e a última leitura
com dados foi de 2,126 ms com pipes anônimos e 1,870 ms com I/O sobreposto.

### Interpretação

A retomada p99 caiu 99,5%, 97,5% e 95,8% com 1, 8 e 32 pipelines.
A vazão do lote contínuo subiu 21,3%, 15,2% e 15,5%. A CPU em rajadas
com 32 pipelines caiu de 5,26% para 2,98% de um núcleo. Com oito
pipelines, a CPU em rajadas e o p99 da primeira leitura aumentaram
ligeiramente. Os lotes curtos são sensíveis à granularidade do relógio.

A vazão exclui o intervalo entre a última leitura e a entrega da captura.
Essa cauda aumentou nos três tamanhos. Com oito pipelines a mediana
passou de 3,079 para 20,537 ms. O p99 de cancelamento também aumentou,
em até 0,956 ms nos três grupos. Com 32 pipelines, a CPU no fluxo contínuo
passou de 31,29% para 34,81%. Uma próxima medição deve separar a chegada
de EOF, a saída do filho e a coleta, antes de avaliar o registro do
handle do processo no grupo de espera.

### Verificação e reprodução

`os_pipeline` e `os_stress` passaram com GC e sem GC, em `-O0` e
`-O2`. Cada execução de estresse inclui 1.000 filhos sequenciais, 32
pipelines com consumidor lento, encerramento antecipado e cancelamento
sob carga com saída parcial. No Linux x86-64 em QEMU, os quatro perfis de
`os_pipeline` e o teste nativo de criação e descarte de filhos também
passaram. Os testes nativos verificam também a
estabilidade da contagem de handles, EOF e fechamento durante uma
leitura ou escrita pendente.

A validação preliminar de um lote com um filho falhou após a compilação.
O aquecimento foi repetido com os mesmos executáveis antes da série
medida. As amostras do aquecimento ficam fora do relatório.

Use `--overlapped` tanto na execução quanto na leitura dos resultados.
Sem a opção o controle histórico de 1 ms continua disponível.

```powershell
./scripts/build-env.ps1
py -3 -B scripts/bench_pipeline_flow.py --overlapped --tn target/release/tn.exe --build target/test-scratch/flow-win --runs 5 --save target/test-scratch/flow-win/samples.txt
py -3 -B scripts/bench_pipeline_flow.py --overlapped --read target/test-scratch/flow-win/samples.txt --runs 5
```

## Windows com espera direta pelos processos

O executor registra os handles dos filhos ativos junto com os eventos
de I/O sobreposto. Os filhos já coletados ficam fora do grupo. A captura
mantém os handles vivos até o executor retirar as esperas. Um processo
que já saiu permanece sinalizado. Quando todos foram coletados e os
dois fluxos chegaram ao EOF, a captura pode terminar sem aguardar outro
intervalo do temporizador.

O limite de 32 registros vale por captura e inclui os pipes. Se faltarem
vagas ou algum recurso não puder ser observado, a verificação temporizada
continua ativa. O prazo absoluto e o cancelamento continuam independentes.

### Comparação com a revisão `02e46249`

Mesmo executável LLVM `-O2 --no-gc`, cinco pares alternados por tamanho
e carga, 90 lotes. Ambos usam I/O sobreposto. O controle omite os handles
dos filhos para reproduzir a espera adaptativa de 1 a 16 ms. O aquecimento
usa o temporizador nas duas estratégias até o início da janela de CPU.

No fluxo contínuo, EOF e saída indicam quando o pai observou o último
EOF e o último processo encerrado, em ms desde a última leitura com dados.
O auxiliar exige dois EOFs e uma saída por filho. A entrega após ambos
mede do último desses eventos até a conclusão do lote. A cauda parte da
última leitura e o total parte da primeira escrita. São medianas
independentes. A taxa exclui a cauda.

| Pipelines | Espera | EOF | Saída | Entrega após ambos | Cauda | Total | MB/s | CPU % |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | timer | 1,657 | 14,049 | 15,316 | 29,389 | 31,316 | 1185,501 | 2,85 |
| 1 | processo | 1,631 | 1,694 | 0,026 | 1,719 | 3,505 | 1174,086 | 0,00 |
| 8 | timer | 2,021 | 11,723 | 12,563 | 24,286 | 35,796 | 1457,710 | 12,59 |
| 8 | processo | 2,276 | 2,285 | 0,113 | 2,398 | 13,954 | 1467,939 | 14,55 |
| 32 | timer | 5,570 | 5,855 | 4,089 | 9,461 | 55,425 | 1454,802 | 34,52 |
| 32 | processo | 5,557 | 5,564 | 0,378 | 5,942 | 52,400 | 1432,203 | 33,01 |

Rajadas e cancelamento em ms. CPU em porcentagem de um núcleo nas rajadas.
Com um filho há só cinco observações de cancelamento e o p99 é o máximo.

| Pipelines | Espera | 1º byte p99 | Retomada p99 | Cauda | CPU % | Cancel. p95 | Cancel. p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | timer | 0,064 | 0,108 | 25,162 | 0,33 | 0,987 | 0,987 |
| 1 | processo | 0,092 | 0,086 | 1,786 | 0,00 | 0,991 | 0,991 |
| 8 | timer | 0,336 | 0,480 | 18,216 | 0,34 | 4,828 | 4,858 |
| 8 | processo | 0,362 | 0,306 | 2,655 | 0,51 | 4,530 | 4,689 |
| 32 | timer | 0,415 | 0,520 | 12,096 | 3,42 | 15,656 | 16,382 |
| 32 | processo | 0,450 | 0,591 | 6,779 | 0,52 | 15,820 | 16,536 |

A cauda do fluxo contínuo caiu 94,2%, 90,1% e 37,2% com 1, 8 e 32
pipelines. A captura terminou mais cedo nos cinco pares de cada tamanho,
medindo desde a última leitura. Com oito pipelines, a detecção da saída
passou de 11,723 para 2,285 ms e a espera após a saída e o EOF caiu de
12,563 para 0,113 ms. O ganho inclui a remoção de uma espera que ainda
ocorria quando o último filho já havia sido coletado.

A taxa de transferência variou entre −1,6% e +0,7%. Com 32 pipelines o
p99 de retomada aumentou 0,071 ms e o de cancelamento aumentou 0,154 ms.
A CPU em rajadas caiu de 3,42% para 0,52% de um núcleo nesse grupo.
O p99 do primeiro byte aumentou nos três tamanhos. A resolução do relógio
de CPU limita as medições dos lotes curtos, inclusive as leituras de 0,00%.

### Validação

No Windows, `os_pipeline`, `os_stress` e o teste nativo `os_spawn`
passaram em `-O0` e `-O2`, com e sem GC. A regressão nativa deixa uma
leitura pendente e bloqueia o primeiro filho. A saída do segundo precisa
acordar o executor antes do prazo, com o temporizador configurado para
10 s. O teste também cobre cancelamento, prazo, descarte, grupo cheio e
a última espera sem filhos ou pipes. No Linux x86-64 com glibc via QEMU,
`os_pipeline` passou nos quatro perfis e `os_spawn` em `-O0` com GC.

```powershell
./scripts/build-env.ps1
py -3 -B scripts/bench_pipeline_flow.py --process-exit --tn target/release/tn.exe --build target/test-scratch/flow-exit --runs 5 --save target/test-scratch/flow-exit/samples.txt
py -3 -B scripts/bench_pipeline_flow.py --process-exit --read target/test-scratch/flow-exit/samples.txt --runs 5
```

## Linux com pidfd

O executor abre um descritor por filho na primeira espera assíncrona que
precisar observá-lo. Tanto `ChildProcess.wait_async` quanto a captura de
pipelines usam esse caminho. O registro do filho mantém o descritor entre
suspensões e o fecha ao liberar o filho. O executor consulta o descritor
com `poll` junto com os pipes e o cancelamento. A coleta do status continua
a cargo do dono do processo. O mecanismo de notificação segue a
[documentação do Linux](https://man7.org/linux/man-pages/man2/pidfd_open.2.html).

A espera adaptativa de 1 a 16 ms atende aos filhos sem descritor, inclusive
quando os headers do sistema não oferecem a chamada, a abertura falha ou
o grupo de 32 registros por captura fica cheio. Um grupo misto mantém as
notificações disponíveis. Os prazos são absolutos. Se não for possível
obter um descritor para o cancelamento, o executor verifica o token a
cada 1 ms. O teste nativo também compila com `TN_DISABLE_PIDFD` para
exercitar o fallback em kernels recentes.

### Comparação com a espera adaptativa

Linux x86-64, Ubuntu 24.04.5 com glibc 2.39, QEMU TCG com quatro vCPUs,
LLVM `-O2 --no-gc`. Mesmo executável para os dois modos, cinco pares em
ordem alternada para cada carga e tamanho. O controle reproduz a espera
da revisão `4f77537b` omitindo os descritores dos processos. Ambos usam
o temporizador durante o aquecimento. O modo `--pidfd` exige exatamente
uma abertura bem-sucedida por filho no lote.

A primeira série coincidiu com compilações no host. As tabelas usam uma
segunda série de 90 lotes com os mesmos binários, sem essas compilações.
Os resultados são da VM e devem ser confirmados em hardware Linux nativo.

Fluxo contínuo de 2 MiB por filho. Os tempos estão em ms e a CPU do pai
em porcentagem de um núcleo. EOF e saída são relativos à última leitura
com dados. A saída pode ser negativa quando o pai ainda tem dados
pendentes de leitura ao detectar o encerramento. A cauda vai da última
leitura à entrega da última captura. O total começa na primeira escrita.
Cada coluna de tempo mostra a mediana dos cinco lotes.

| Pipelines | Espera | EOF | Saída | Entrega após ambos | Cauda | Total | MB/s | CPU % |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | adaptativa | 0,413 | 2,366 | 3,010 | 5,465 | 30,625 | 78,529 | 20,97 |
| 1 | pidfd | 0,115 | -0,144 | 0,072 | 0,184 | 29,182 | 72,088 | 25,57 |
| 8 | adaptativa | 0,975 | -2,469 | 5,138 | 5,568 | 209,433 | 82,137 | 67,59 |
| 8 | pidfd | 1,250 | -1,937 | 4,714 | 5,900 | 209,399 | 82,444 | 67,79 |
| 32 | adaptativa | 8,394 | -9,144 | 25,755 | 33,045 | 899,960 | 77,508 | 89,48 |
| 32 | pidfd | 6,463 | -10,360 | 27,535 | 34,025 | 912,265 | 76,453 | 90,59 |

Rajadas e cancelamento em ms. A CPU corresponde às rajadas. Com um
pipeline, o p99 de cancelamento é o maior de apenas cinco valores.

| Pipelines | Espera | 1º byte p99 | Retomada p99 | Cauda | CPU % | Cancel. p95 | Cancel. p99 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | adaptativa | 0,408 | 0,169 | 3,942 | 0,84 | 2,623 | 2,623 |
| 1 | pidfd | 0,399 | 0,309 | 1,171 | 0,24 | 1,410 | 1,410 |
| 8 | adaptativa | 1,054 | 2,360 | 1,040 | 4,74 | 6,818 | 7,473 |
| 8 | pidfd | 0,987 | 2,171 | 0,952 | 1,59 | 8,113 | 9,126 |
| 32 | adaptativa | 4,215 | 6,136 | 0,533 | 29,00 | 21,698 | 23,380 |
| 32 | pidfd | 3,771 | 5,846 | 0,747 | 6,61 | 22,916 | 26,129 |

O ganho mais consistente foi a redução de CPU em rajadas. Com 1, 8 e 32
pipelines, o consumo relativo caiu 71%, 67% e 77%. Na primeira série
as reduções foram 67%, 60% e 71%. Com 32 pipelines, o p99 de cancelamento
aumentou nas duas séries, de 25,204 para 31,095 ms na primeira e de
23,380 para 26,129 ms na segunda.

No fluxo contínuo, a taxa variou de −8,2% a +0,4% na segunda série.
Com um filho, a cauda adaptativa variou entre 0,28 e 6,04 ms, enquanto
a mediana com pidfd ficou em 0,184 ms. Com 8 e 32 filhos, o último
encerramento já era observado antes da última leitura na mediana.
Nesses dois grupos, a notificação direta não reduziu a cauda na segunda
série. Com 32 pipelines, 27,535 ms decorreram entre a observação de ambos
os eventos e a entrega. A medição inclui agendamento e conclusão da captura,
sem isolar o custo de cada um.

### Testes e reprodução

No Linux, `os_pipeline`, `os_stress` e o teste nativo `os_spawn` foram
executados com GC e sem GC em `-O0` e `-O2`. A matriz repetiu
`os_pipeline` e `os_spawn` com o fallback forçado. O teste nativo verifica
saída sem EOF, prazo, cancelamento, reutilização do descritor, espera
mista e descarte. As verificações ficam ativas mesmo se a ferramenta de
compilação definir `NDEBUG`.

Em um host Linux com o compilador de release configurado, use o mesmo
diretório para os dois binários e um arquivo novo para as amostras.

```sh
python3 -B scripts/bench_pipeline_flow.py --pidfd --build target/test-scratch/flow-pidfd --tn target/release/tn --runs 5 --save target/test-scratch/flow-pidfd/samples.txt
python3 -B scripts/bench_pipeline_flow.py --pidfd --read target/test-scratch/flow-pidfd/samples.txt --runs 5
```

Para a VM, gere o roteiro com `--pidfd --shell --runs 5` e use
`--pidfd --read` sobre a saída serial da execução.

## Cancelamento compartilhado no Linux

### Diagnóstico

Na revisão `1808a6e0`, cada captura assíncrona sinalizava todos os seus
estágios e chamava a coleta bloqueante antes que a próxima captura pudesse
sinalizar os próprios filhos. Esse custo se acumulava quando várias
capturas compartilhavam o token.

Um executável de diagnóstico mediu as chamadas a `tn_os_child_terminate`
e `tn_os_child_wait`. A tabela mostra medianas de três lotes com pidfd em
ms. A primeira e a última sinalização são relativas ao pedido de
cancelamento. O tempo em coleta soma os intervalos dentro de
`tn_os_child_wait` por lote, incluindo a liberação do filho.

| Pipelines | Versão | Primeira sinalização | Última sinalização | Tempo em coleta | Última entrega |
| --- | --- | --- | --- | --- | --- |
| 8 | anterior | 0,229 | 6,734 | 6,441 | 7,486 |
| 8 | atual | 0,209 | 0,456 | 0,341 | 2,574 |
| 32 | anterior | 0,175 | 26,971 | 23,871 | 27,576 |
| 32 | atual | 0,170 | 1,303 | 0,816 | 9,983 |

A captura agora sinaliza os estágios ativos e cede uma vez o executor
às demais tarefas prontas. Aguarda a saída dos filhos de forma assíncrona
antes de coletar os status em ordem. A saída parcial e a causa da
interrupção ficam preservadas. O prazo e o cancelamento interrompem a
comunicação. A limpeza obrigatória continua até a coleta, mesmo quando
o prazo já venceu. Se a espera por prontidão falhar, a coleta final ainda
é executada. A captura síncrona mantém a sequência anterior.

### Comparação intercalada

O benchmark `bench_pipeline_flow.py --pidfd` usou o mesmo auxiliar,
2 MiB por filho no fluxo contínuo e cinco lotes por caso em Linux x86-64
com glibc 2.39, QEMU TCG com quatro vCPUs e LLVM `-O2 --no-gc`. Para cada
par de modos atuais, a VM executou também o binário da revisão
`1808a6e0` com pidfd, alternando sua posição entre os dois modos e as
extremidades do par. Foram 135 lotes, sem a instrumentação do diagnóstico.

O controle adaptativo usa o temporizador na espera pelos processos durante
a captura. Os dois modos atuais compartilham a limpeza assíncrona, que
pode usar pidfd quando disponível. A matriz funcional exercita também
a compilação com pidfd desabilitado. Os percentis estão em ms, a CPU
em porcentagem de um núcleo e a vazão em MB/s decimais. A latência de
cancelamento inclui a entrega dos dados parciais e a coleta dos filhos.
Com um filho, o p99 é o máximo de cinco medições.

| Pipelines | Modo | Cancel. p50 | p95 | p99 | CPU em rajadas (%) | Retomada p99 | MB/s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | pidfd anterior | 1,478 | 2,628 | 2,628 | 0,37 | 0,328 | 81,310 |
| 1 | adaptativa atual | 1,321 | 1,923 | 1,923 | 0,88 | 0,214 | 81,198 |
| 1 | pidfd atual | 1,303 | 1,456 | 1,456 | 0,39 | 0,415 | 77,029 |
| 8 | pidfd anterior | 4,632 | 7,531 | 8,329 | 1,56 | 3,487 | 81,945 |
| 8 | adaptativa atual | 2,141 | 3,839 | 3,953 | 4,91 | 2,227 | 80,261 |
| 8 | pidfd atual | 2,606 | 3,471 | 3,526 | 1,60 | 2,365 | 78,828 |
| 32 | pidfd anterior | 14,666 | 26,199 | 30,467 | 7,72 | 5,247 | 77,775 |
| 32 | adaptativa atual | 6,682 | 9,098 | 10,214 | 30,44 | 5,606 | 73,096 |
| 32 | pidfd atual | 8,016 | 10,438 | 10,830 | 8,26 | 5,587 | 77,498 |

O p99 de cancelamento com pidfd caiu 44,6%, 57,7% e 64,5% frente à
revisão anterior. Com 32 pipelines, todos os lotes atuais com pidfd
terminaram em até 11,06 ms. O lote mais rápido da revisão anterior
levou 25,43 ms. No mesmo tamanho, a CPU em rajadas passou de 7,72%
para 8,26% de um núcleo. Ainda ficou 72,9% abaixo do controle adaptativo.
A vazão contínua variou de −5,3% com um pipeline a −0,4% com 32.

Com 32 pipelines, o p99 atual com pidfd ficou 0,616 ms acima do
controle adaptativo na série principal. Em uma repetição separada de
12 pares alternados, restrita ao cancelamento de 32 pipelines, foram
384 capturas por modo. Os p99 foram 10,480 ms com pidfd e 10,512 ms
com o controle adaptativo. A mediana do tempo até a última entrega
por lote ficou em 9,585 e 9,311 ms, respectivamente. O pidfd terminou
primeiro em cinco dos 12 pares. Assim, o ganho sobre a revisão anterior
é claro nesta VM. A ordem entre os dois modos atuais variou por série.
Os resultados em QEMU ainda precisam de confirmação em Linux nativo.

A validação de `os_pipeline` usa oito comandos com o mesmo token e
confere a saída parcial e o status de cada um. No Linux, passaram os
quatro perfis de `os_pipeline`, `os_stress` e `os_spawn`, além de
`os_pipeline` e `os_spawn` com pidfd desabilitado. No Windows, passaram
`os_pipeline` e `os_stress` nos quatro perfis. Cada perfil combina
`-O0` ou `-O2` com GC habilitado ou desabilitado.
