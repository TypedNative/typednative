# Validação da stdlib e cache de compilação TLS

Base de comparação `7355b27c` na main local, Windows x64. As alterações
locais de compilação incremental, provedor pré-compilado e GC ficaram
fora do checkout de validação.

## Isolamento por checkout

Em cada árvore, execute o script dessa árvore. Por exemplo, no Windows
com as ferramentas nativas configuradas, os comandos são

```powershell
py -3 -B scripts/test_cargo_checkout.py
py -3 -B scripts/cargo_checkout.py test --locked --release --workspace --no-fail-fast
```

No Linux use `python3` no lugar de `py -3`. O [lançador](../../scripts/cargo_checkout.py)
define os diretórios de build e de artefatos finais em `target`, limita os
temporários e o cache de runtime à árvore e remove `TN_TEST_TN` herdado.
Assim os testes do driver usam o executável que o Cargo compilou para eles.
As variáveis da sessão que chamou o script permanecem intactas. Invocações
diretas de Cargo continuam respeitando as variáveis externas.

A [regressão](../../scripts/test_cargo_checkout.py) usa dois pacotes do
mesmo nome e versão que imprimem valores diferentes. Alterna as árvores
sem editar o código e confere a data de modificação dos executáveis. Na
medição em release, a sequência foi A, B, A, B, A, B. O diretório
compartilhado entregou A, B, B, B, B, B. Com os diretórios separados as
seis saídas foram corretas. As escritas dos processos ficaram em 2.199.116
e 2.201.240 bytes respectivamente. O benefício aqui é a correção dos
resultados, sem economia significativa de escrita.

## OpenSSL com dois processos concorrentes

O primeiro acerto de cache dispensa o bloqueio. Em caso de falta, o
[linker](../../crates/link/src/lib.rs) bloqueia um arquivo por chave e
[revalida o provedor](../../crates/link/src/tls_provider/openssl.rs)
antes de remover uma entrada danificada ou iniciar a compilação. O bloqueio
dura até a publicação por renomeação. O sistema libera o bloqueio quando
o processo fecha o descritor, inclusive após falha. Manter o arquivo
`.lock` evita separar processos que esperam pelo mesmo arquivo.

Build do exemplo com `cargo build --locked --release -p link --example tls_provider`.
Para cada versão, iniciar duas instâncias de `tls_provider` simultaneamente
com o mesmo diretório de cache vazio e esperar as duas terminarem.
Usar o mesmo caminho das fontes, ferramentas e opções nas duas versões.
Comparar as listas de arquivos retornadas e fazer uma terceira chamada
com o cache aquecido. A contagem de compilações observou os diretórios
de trabalho ativos de `tls-provider/tn_build` a cada 200 ms.

| Medição | Antes | Depois |
| --- | ---: | ---: |
| Pico de compilações para a mesma chave | 2 | 1 |
| Bytes de escrita dos processos, incluindo a chamada quente | 414.896.452 | 207.428.181 |
| Bytes de escrita dos processos na chamada quente | 3.838 | 3.835 |
| Bytes de escrita do volume E | 598.489.088 | 229.237.248 |
| Tempo do cenário | 559,08 s | 291,18 s |

Uma rodada por versão, mesmo SSD. A contagem da árvore de processos usa
`WriteTransferCount` de um Job Object do Windows, incluindo os filhos e
I/O que pode ficar em cache. A escrita do volume usa a diferença do contador
bruto `Win32_PerfRawData_PerfDisk_LogicalDisk.DiskWriteBytesPersec` em E,
com três segundos adicionais para drenagem. Inclui atividade de terceiros
e sofre influência do cache do Windows. A queda de 50,0% nos processos e a
queda observada de 61,7% no volume não medem diretamente o desgaste físico
das células NAND. Os números não incluem a construção do compilador, a
suíte geral nem as VMs.

## Regressões de execução concorrente

Na primeira passagem geral dois testes falharam sob carga.

- Em [f0b](../../crates/driver/tests/f0b.rs), dois testes podiam limpar
  o mesmo diretório temporário durante o uso. Cada um agora tem seu
  próprio diretório. O par passou três vezes em paralelo e o alvo completo
  passou com 16 testes.
- A [captura de pipelines](../../crates/driver/tests/os_pipeline.tn)
  exigia a saída parcial e o status de filhos que podiam nem ter iniciado.
  Aumentar a espera fixa para um segundo ainda falhou em duas das 12
  execuções sob carga. Agora o [filho de teste](../../crates/driver/tests/os_process.rs)
  descarrega o prefixo, força a captura a progredir escrevendo em stderr
  e sinaliza prontidão no diretório privado. O cancelamento compartilhado
  espera pelos oito filhos, com um limite de preparação. Nos casos de
  expiração durante a execução o prazo de teste é de dois segundos para
  iniciar os processos que dormem por 20 segundos. Continuam as verificações
  de status, bytes, cancelamento antecipado e prazos de 20 ms dos pipes.
  A biblioteca mantém os mesmos prazos e a mesma lógica de cancelamento.

## Cobertura de rede

O [workflow Linux](../../.github/workflows/process-net-linux.yml)
inclui os testes de isolamento, coordenação de compilação, propriedade do
transporte e o alvo `tls_async`. Cada job escolhe sua otimização com
`TN_NET_OPT`. Sem essa variável, `tls_async` continua cobrindo os dois
níveis. O job opcional de conformidade usa h2spec 2.6.0 com verificação
do arquivo e executa os dois servidores.

A validação local usou Windows x64 e Ubuntu 24.04.5 x64 com glibc 2.39
no QEMU. O Cargo no Windows produziu os executáveis Rust para Linux.
Dentro da VM, o compilador Linux, Clang 18 e o provedor OpenSSL executaram
localmente com Node 22.14. Os testes de pipelines usaram a matriz de
compilação cruzada existente e execução no QEMU. Nenhum job remoto do
GitHub Actions foi disparado.


| Verificação | Windows | Linux em QEMU |
| --- | --- | --- |
| Coordenação de compilação do OpenSSL | 2/2 | 2/2 |
| `owning_transport_error_*` | 2/2 por nível | 2/2 por nível |
| TLS assíncrono | 9/9 | 3 verificações estáticas e 6/6 casos de execução por nível |
| h2spec, servidor sync e async | 8 × 146/146 | 8 × 146/146 |
| Pipelines ajustados | 3 repetições × 4 perfis | 4 perfis com pidfd e 4 com fallback forçado |

Os quatro perfis combinam `-O0` e `-O2` com GC e sem GC. A verificação
de balanço de alocações do TLS é específica do modo sem GC. O h2spec
terminou sem casos pulados. No Linux, a VM precisou de um shell para o
build do provedor e de `tls_engine_fixtures.h` no caminho esperado pelo script Node.
Depois de corrigir o ambiente, os casos afetados passaram.

## Execução geral no Windows

A primeira execução em release terminou com 3.111 aprovações, as duas
falhas descritas acima e 9 ignorados. A segunda execução inteira, já com
a correção de `f0b`, terminou com **3.113 aprovações, zero falhas e
9 ignorados**. Foram 264 resultados de alvos, incluindo 23 de documentação
com um exemplo aprovado, um ignorado e nenhuma falha. Os outros oito
ignorados são medições manuais, geração de carga, estresse de processos
e a conformidade externa executada separadamente.

A segunda execução já havia compilado a versão anterior do teste de
pipelines quando a sincronização ficou pronta. Aquele binário passou
na suíte. Após recompilar a versão final, o alvo `os_process` passou
com 4 aprovações e um teste de estresse ignorado, além das repetições
da matriz indicadas acima.
