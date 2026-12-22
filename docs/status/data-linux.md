# Portabilidade de YAML, CSV, aleatoriedade, logs, tracing e métricas em Linux

## Disco cheio no QEMU

Base `9e8a19e5`, Linux x86-64, Ubuntu 24.04.5, glibc 2.39. Passaram as
20 execuções de `log_cases`, `log_p0`, `log_p1`, `log_write_failure` e
[`log_disk_full`](../../crates/driver/tests/log_disk_full.tn), em `-O0` e
`-O2` com e sem GC. O último caso exige montagem no convidado e fica
separado das suítes que rodam sem privilégios no host.

Com o compilador e o toolchain cruzado Linux configurados, usar um
diretório de saída novo. No Windows, executar o ambiente de build do
repositório antes destes comandos.

```powershell
py -3 -B scripts/test_data_linux.py --tn target/release/tn.exe --target-triple x86_64-unknown-linux-gnu --log-full --out target/test-scratch/log-full
py -3 -B scripts/qemu_linux.py target/test-scratch/log-full --log-full
```

O [executor](../../scripts/data_linux/run.sh) monta um `tmpfs` de 64 KiB
em cada modo e valida o tipo, o tamanho e a contagem de blocos livres
antes do teste. Só grava uma quantidade fixa de dados na VM. A imagem
base é reutilizada. As verificações incluem os bytes dos arquivos finais.

- **Escrita e flush.** Sem blocos livres, uma escrita direta retornou
  `Io(NoSpace)`. O `flush` de `File` não tem buffer para descarregar.
  Um escritor de teste sobre arquivo real adiou a escrita até o `flush`,
  que retornou `Io(NoSpace)`. Após a liberação de espaço, dois flushes
  produziram exatamente um registro.
- **Escrita parcial.** Só os três bytes `INF` couberam na página final.
  A rotação preservou o prefixo sem repetir a linha. O mesmo destino
  voltou a escrever após a remoção do arquivo de preenchimento.
- **Fila e retenção.** De cinco admissões, duas falharam e três foram
  entregues após liberar espaço. A fila ficou vazia, sem rejeições ou
  descartes. As barreiras que cobrem as falhas preservaram
  `SinkFailed(Io(NoSpace))`. Com retenção de um arquivo, a rotação
  preservou o arquivo externo `.1`, removeu `.2` e manteve `.3`.

Este ensaio verifica falta de espaço e recuperação. Não verifica
durabilidade após queda de energia ou erros tardios de sincronização.

## Revisão 133 — CSV tipado em 18/12/2026

A matriz focada passou em 20 execuções por plataforma, em Windows e Linux
x86-64 (Ubuntu 24.04.5, glibc 2.39 via QEMU). Os quatro programas de CSV e
a [regressão de ownership](../../crates/driver/tests/optional_ctor_ownership.tn)
rodaram com e sem GC em `-O0` e `-O2`. A regressão de construtores de structs e
enums obteve 10 alocações e 10 liberações em cada execução sem GC.

O [teste de CSV tipado](../../crates/driver/tests/csv_typed.tn) cobre a
leitura byte a byte, campos opcionais, padrões, aliases e conflitos no
cabeçalho, inclusive quando não há linhas de dados. Verifica também
delimitador configurável, quebra de linha dentro de aspas, registro final
sem terminador, campos obrigatórios inválidos e descarte em erro.
A suíte de serde do parser passou em nove testes no host.

## Revisão 130 em 18/12/2026

A matriz passou nas 60 execuções e nos quatro scanners nativos. Inclui YAML multidocumento e tipado, derive de CSV, propagação de tracing, disco cheio por /dev/full e escrita parcial com RLIMIT_FSIZE. O processo da VM limita somente seus próprios arquivos de teste.


O [workflow](../../.github/workflows/data-linux.yml) roda sob demanda e em pull requests que alteram os arquivos monitorados. Usa a [matriz LLVM](../../scripts/linux_matrix.py) compartilhada com a suíte de texto e os mesmos programas dos testes do driver.

## Reprodução em Linux x86-64

Use o toolchain Rust do projeto, Clang, Python 3.10 ou posterior, coreutils e cmp. Escolha um diretório de saída novo.

```sh
cargo build --locked -p driver --bin tn
python3 scripts/test_data_linux.py --out target/data-linux
sh target/data-linux/run.sh
```

Para compilar em outro sistema, use `--tn` e `--target-triple x86_64-unknown-linux-gnu` com Clang e bibliotecas compatíveis com o destino. Copie o pacote preservando os bits de execução dos binários ou restaure essas permissões no Linux. O [executor](../../scripts/data_linux/run.sh) usa um diretório temporário por rodada e limita cada processo a 120 segundos. Define `TN_GC_THRESHOLD=1` e `TN_PARALLEL_WORKERS=4`.

## QEMU local com imagem-base reutilizável

O [executor do QEMU](../../scripts/qemu_linux.py) usa Linux x86-64 sem disco virtual e sem rede. A primeira inicialização verifica o SHA-256 do Ubuntu Base e gera um arquivo `newc` comprimido com o sistema e o programa de inicialização. Cada execução acrescenta outro arquivo `newc` com o script e os executáveis. O kernel descompacta ambos na RAM. Ao sair, inclusive em caso de erro ou timeout, o executor trunca somente a camada de testes.

O bloqueio exclusivo protege a base contra dois executores simultâneos. Na próxima inicialização, o tamanho e o hash do prefixo permitem descartar uma camada interrompida. Mudanças na imagem de origem fixada, no programa de inicialização ou no auxiliar de desligamento invalidam o cache. Uma base íntegra ocupa 32.351.761 bytes nesta máquina.

O diretório local padrão é `target/tls-toolchain/linux-vm`. Pode ser selecionado com `TN_VM_HOME` ou `--home`. O executor usa os arquivos já instalados, sem downloads.

- `qemu/qemu-system-x86_64.exe`, suas DLLs e `qemu/share` no Windows. No Linux o executável dispensa a extensão.
- Kernel `vmlinuz`, auxiliar Linux `net-gate/poweroff` e `net-gate/ubuntu/ubuntu-base-24.04.5-base-amd64.tar.gz`.
- O cache gerado usa `tn-base.cpio.gz`, `tn-base.sha256` e `tn-base.lock`.

Para repetir a matriz de log, tracing, métricas e CSV tipado no checkout Windows do disco E, use um compilador atualizado e um diretório novo para o pacote. O adaptador local de Clang encaminha o destino Linux ao Zig. Em outra máquina, forneça o toolchain cruzado correspondente.

```powershell
. ./target/https-env.ps1
./scripts/build-env.ps1
$env:TN_VM_HOST_CLANG = "$PWD/target/tls-toolchain/llvm/bin/clang.exe"
$env:TN_VM_ZIG = "$PWD/target/tls-toolchain/zig-x86_64-windows-0.15.2/zig.exe"
$env:ZIG_GLOBAL_CACHE_DIR = "$PWD/target/tls-toolchain/zig-cache"
$env:ZIG_LOCAL_CACHE_DIR = "$PWD/target/tls-toolchain/zig-local"
$env:Path = "$PWD/target/glibc-1b03b0b6/cross;$env:Path"
py -3 -B scripts/test_data_linux.py --tn target/debug/tn.exe --target-triple x86_64-unknown-linux-gnu --log-csv --out target/tmp/data-log-csv
py -3 -B scripts/qemu_linux.py target/tmp/data-log-csv --log-csv
```

Para repetir os testes sem recompilar, reutilize o pacote com o último comando. Use `--opt O0` ou `--opt O2` para enviar só uma otimização. Omitir `--log-csv` na geração e na execução seleciona a suíte completa. O executor exige os marcadores de sucesso de todos os modos solicitados e o status final do Linux.

## Métricas no Linux em 18/12/2026

Com a base `ed970c7a` e [std.metrics](../../crates/resolve/src/std_metrics.tn),
passaram os 24 casos de `--log-csv` no QEMU com Ubuntu 24.04.5 x86-64 e
glibc 2.39. Foram seis programas em `-O0` e `-O2`, com e sem GC.
O [teste de métricas](../../crates/driver/tests/metrics.tn) verifica saturação,
valores não finitos, limites inválidos, cópia dos limites, contagem por
intervalo e 500 observações sem alocações adicionais. A camada temporária
ocupou 23.750.171 bytes. A imagem-base foi reutilizada.

## Tracing no Linux em 17/12/2026

Com a base local `70f3b024` e a adição de [tracing](../../crates/driver/tests/tracing.tn),
a suíte `--log-csv` passou em 20 de 20 execuções. Os cinco programas
rodaram com e sem GC em `-O0` e `-O2` no Ubuntu 24.04.5 x86-64 com
glibc 2.39. A execução usou `TN_GC_THRESHOLD=1` e quatro workers.
O teste de tracing verifica os identificadores, a relação entre spans,
a propagação após suspensão, o isolamento entre tarefas e os registros
JSON. Sem GC, o executor também exige equilíbrio entre alocações e
liberações. O QEMU reutilizou a base de 32.351.761 bytes e gerou uma
camada temporária de 20.536.045 bytes.

## Validação de 17/12/2026 em QEMU

Base local `bdfdce7f` com as alterações desta revisão. Compilação cruzada LLVM no Windows, Linux 6.18.60 x86-64, Ubuntu 24.04.5, glibc 2.39 e quatro vCPUs. Cada coluna inclui o [CSV tipado](../../crates/driver/tests/csv_typed.tn) e os três programas de log. A rodada final executou os 16 casos em uma inicialização com a base reutilizada.

| Programa | -O0 com GC | -O0 sem GC | -O2 com GC | -O2 sem GC |
| --- | --- | --- | --- | --- |
| csv_typed | passou | passou | passou | passou |
| log_cases | passou | passou | passou | passou |
| log_p0 | passou | passou | passou | passou |
| log_p1 | passou | passou | passou | passou |

Com `-O2` e `TN_GC_THRESHOLD=1`, a cópia dos campos de contexto corrompia valores em `log_p0` e `log_p1`. Em `log_p0`, o texto `api` virou `ser` e o número `443` virou `por`. O controle sem GC e o controle com limiar de 10 MiB passaram. O [logger](../../crates/resolve/src/std_log.tn) agora copia primeiro a chave, evitando manter o valor duplicado temporário durante essa alocação, inclusive para objetos aninhados. O teste conserva o limiar de um byte. A [investigação da Fase 18](phase-18.md) reproduziu a falha sem o logger e corrigiu a representação do enum no LLVM. Os 16 casos voltaram a passar após a correção.

### Espaço e volume de escrita

Medição local no E pelo tamanho alocado no NTFS. O escopo inclui `target/tls-toolchain/linux-vm`, os três `vm.gz` das rodadas de sincronização, glibc e processos e os cinco `*initramfs*.gz` avulsos de `target/tls-toolchain`. Os caches de compilação ficam fora da conta.

| Medida | Antes | Depois | Redução |
| --- | ---: | ---: | ---: |
| Espaço alocado no conjunto medido | 3.681.964.368 B | 1.131.434.464 B | 69,27% |
| Bytes de imagem por repetição da matriz de 16 casos | 59.717.919 B | 19.063.948 B | 68,08% |

Foram removidos 88 arquivos gerados ou redundantes, incluindo o instalador, emuladores fora do fluxo x86-64 e imagens antigas. Permanecem as distribuições originais, os pacotes, os logs e o kernel. A conta final inclui três DLLs vinculadas por hard links a arquivos preexistentes no mesmo volume. A criação desses links não duplicou os dados.

O tamanho anterior da imagem foi reproduzido em memória com o empacotamento integral anterior e os mesmos 16 executáveis finais. O novo valor corresponde à camada efetivamente anexada e descartada. A primeira geração acrescenta uma única gravação da base e seu pequeno arquivo de verificação. A comparação exclui compilação, metadados do sistema de arquivos e gravações internas do SSD. Os controles locais verificaram exclusão mútua, recuperação de camada interrompida, truncamento em falha e reconstrução após corrupção do cache.

## Cobertura e resultados locais

Em 15/12/2026, o compilador local sobre a base `23ff2157` gerou os executáveis no Windows. A matriz rodou em QEMU com Linux 6.18.60 x86-64, Ubuntu 24.04.5 e glibc 2.39. O workflow hospedado ainda não foi executado.

| Módulo | -O0 com GC | -O0 sem GC | -O2 com GC | -O2 sem GC |
| --- | ---: | ---: | ---: | ---: |
| std.yaml | 2/2 | 2/2 | 2/2 | 2/2 |
| std.csv | 3/3 | 3/3 | 3/3 | 3/3 |
| std.rand | 3/3 | 3/3 | 3/3 | 3/3 |
| std.log | 1/1 | 1/1 | 1/1 | 1/1 |

- YAML cobre ida e volta, erros posicionais e linkedição da escrita sem o leitor.
- CSV cobre cortes em bytes, delimitadores, cabeçalhos, largura e limite por registro. Sem GC, os dois casos incrementais exigem equilíbrio entre alocações e liberações. Em separado, as versões SSE2 e escalar do scanner C passaram em ambos os níveis de otimização, com 132.840 verificações por execução. Esses quatro testes independem do GC.
- Aleatoriedade cobre vetores determinísticos, preenchimento de 65.667 bytes pelo sistema e limpeza após falha parcial simulada em cópia isolada. A inspeção local dos 12 ELF de aleatoriedade confirmou a importação de `getrandom` apenas nos quatro casos do provedor real.
- Logs cobrem filtragem, JSON Lines, timestamp, stderr, append, erros e concorrência. O executor exige os 64 registros completos, uma vez cada, em qualquer ordem. Um controle local aceitou a ordem inversa e rejeitou uma duplicata que manteve a contagem total.

A chamada aninhada que formatava o nível de log causava `E1101` na compilação. O formatador agora escreve o rótulo ASCII fixo de cada nível com as aspas do formato JSON. Mensagens e campos continuam passando pelo serializador.
