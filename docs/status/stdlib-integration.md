# Integração da biblioteca padrão após a revisão 135

## P0 — subprocessos e descarte

Base `893540ad`. Validamos uma seleção dos fontes do Git com os arquivos
desta etapa no mesmo diretório de build. A seleção exclui o daemon, as
mudanças de cache, HTTP/2 e as mudanças do coletor.

- O mesmo programa com leituras após `wait` e `detach` passou em `tn check`
  antes e foi rejeitado com E1101 nos dois pontos depois. O teste
  [de empréstimos](../../crates/driver/tests/os_child_borrows.tn) verifica
  os 11 usos inválidos por linha e código sem executar o programa.
- O proprietário mantém os streams vivos durante a suspensão. A espera
  ilimitada fecha stdin antes de aguardar, e a interrupção de uma espera limitada
  preserva o filho. A captura e o pipeline entram juntos porque o teste
  de abandono exercita a fila de lançamento e o encerramento do grupo.
- A base já passou nas regressões adicionadas para a reatribuição
  condicional e o empréstimo do conteúdo de `match`. Não foi necessário
  alterar a semântica do compilador para esses casos.
- Em Windows x64, a compilação LLVM de `os_pipeline.tn` com o compilador
  release, GC e `-O0` ultrapassou 120 s antes da interrupção. O rastreamento
  localizou o custo em `apply_debug_info`. Emitindo as anotações em uma
  passagem, a primeira compilação levou 13,77 s. Medidas individuais sob
  carga concorrente, sem estimativa de ganho percentual. O teste do backend
  verifica nomes com prefixo em comum, variáveis e locais por bloco.

### Verificação

- Windows, cinco testes nativos, dez testes do driver e um do backend LLVM.
  O estresse ignorado por padrão foi executado separadamente. Nos dois modos
  de memória o teste nativo de abandono começou e terminou com 78 handles.
- Windows x64 e Linux x86-64 com glibc via QEMU, `os_pipeline.tn` em
  `-O0` e `-O2`, com e sem GC. Em `-O2` nos dois modos, `os_stress.tn`
  verifica 1.000 filhos sequenciais, 32 pipelines simultâneos, cancelamento
  e saída parcial por execução. A imagem-base foi reutilizada.

## P1 — integração e posições de erros

As permissões e consultas tipadas de ambiente e argumentos completam o
trabalho de processos integrado no P0. A espera continua usando um prazo
absoluto. A criação nativa já iniciada e a coleta final podem ultrapassá-lo.
O histórico da [Fase 51](phase-51.md) mantém o registro dessas limitações.

### Formatos

A [revisão 136](../plans/phase-50-core-standard-library.md) acrescenta
`position` a `JsonDecodeIssue` e `TomlDecodeIssue`. A conversão bem-sucedida
não faz uma segunda leitura. Só na falha, JSON percorre tokens do caminho
e TOML consulta a posição guardada pelo parser nativo em uma segunda análise.
Os conversores do usuário só executam uma vez. Os testes de precisão e
conversores verificam aliases com escapes, `flatten`, índices, chaves com
ponto, ausência e valores separados da fonte. Em ambos os sistemas os dois
programas passaram nos quatro modos, com balanço de alocações sem GC.

### Rede

A integração inclui políticas do cliente, cache com variantes, proxy,
cookies, upload de arquivos, roteamento, HTTP/2 e negociação ALPN. Arquivos
e multipart mantêm o transporte HTTP/1.1. A política evita repetir uma
fonte de upload sem contrato de reposicionamento no HTTP/2.

- Windows x64, 250 testes de parser, resolução e backend LLVM, seis de FS,
  entradas e saída, oito de HTTP e sete nativos de HTTP/2, framing e TLS.
- QEMU Linux x86-64, glibc 2.39. Os vetores HPACK, limites de cabeçalho,
  multiplexação e controle de fluxo passaram em `-O0` e `-O2`. Corrigimos
  a inclusão de `arpa/inet.h` no gerador e mantivemos ativos os asserts
  de inicialização mesmo quando o compilador define `NDEBUG`.
- A [matriz Linux](../../.github/workflows/process-net-linux.yml) separa
  os testes regulares, o estresse e a conformidade externa. Execute
  `python3 scripts/test_process_linux.py --out target/process-net --stress`
  em um diretório de saída novo, seguido de `sh target/process-net/run.sh`.
  O pacote também funciona com o executor QEMU e um compilador cruzado.
  O programa nativo HTTP/2 não usa TLS. A negociação direta com Node
  e o h2spec sobre TLS exigem um host com o provedor TLS daquele sistema.
  O job remoto não foi disparado nesta revisão.

As cinco suítes HTTPS do driver passaram no Windows. Incluem roteamento e
controle de fluxo com Node, proxy TLS e isolamento da autenticação.
O teste com um peer Node negocia TLS diretamente. O teste externo de
conformidade utiliza o adaptador de loopback documentado no
[backlog de HTTP/2](http2-backlog.md).

O h2spec 2.6.0 atingiu o limite de conexão de dois segundos na primeira
execução de cada binário. Reutilizando os dois executáveis com o limite
externo de dez segundos, os quatro pares de papel e GC passaram em 146/146
casos cada. O prazo do servidor permanece em cinco segundos. A repetição
usou diretamente o adaptador e a linha de comando ajustada, sem recompilar
as fixtures. O efeito do cache do host na primeira conexão não foi isolado.

## P2 — medições e espera assíncrona

### Pipelines

A primeira espera continua em 1 ms. Após rodadas vazias, o intervalo
dobra até 16 ms. Uma transferência restaura o intervalo inicial. No Linux
o executor também observa stdin gravável, stdout e stderr legíveis, EOF
e erros. A sondagem temporizada continua cobrindo a saída dos filhos mesmo
quando um descendente mantém o pipe aberto. O cancelamento usa um sinal
compartilhado, com sondagem curta se não for possível criar o sinal.
O prazo absoluto prevalece sobre o intervalo. A API síncrona não mudou.

Windows x64, LLVM `-O2 --no-gc`, dez pares de execuções alternadas, sem
estresse em paralelo. A base foi `ad2c3cf7` com os mesmos contadores de
teste na espera de 1 ms. Cada filho dorme por 30 s. Após 1 s de aquecimento
o programa verifica quantos lançamentos foram entregues e mede 500 ms
ociosos antes de cancelar todos. A tabela mostra medianas por processo
pai e percentis por pipeline do pedido de cancelamento até a devolução
da saída parcial, incluindo o encerramento e a coleta dos filhos.

| Pipelines | Esperas concluídas/s antes → depois | CPU do pai antes → depois | p95 (ms) | p99 (ms) |
| --- | --- | --- | --- | --- |
| 1 | 97,3 → 44,2 | 0 → 0% | 1,022 → 1,198 | 1,022 → 1,198 |
| 8 | 776,5 → 341,5 | 3,04 → 3,10% | 5,026 → 4,996 | 5,221 → 5,243 |
| 32 | 14.644,4 → 1.393,2 | 47,79 → 6,20% | 16,499 → 16,629 | 17,188 → 17,520 |

Os contadores medem conclusões de espera do pipeline, não interrupções de
hardware. CPU representa a fração de um núcleo por `GetProcessTimes`.
Um zero pode indicar resolução insuficiente. Com 10 e 80 observações, o
p99 das duas primeiras linhas é o máximo. As 320 observações do último
grupo compartilham dez cancelamentos. Não há garantia de melhoria de
latência. Em uma rodada exploratória sob carga concorrente, o p99 com 32
pipelines variou de 18,845 para 24,841 ms.

O registro de lançamento desta linha de comando exigiu 224 bytes por
filho, sem a instrumentação. Cada captura reserva 32 KiB para transferência
(1 MiB com 32 capturas), fora a saída coletada. O tempo médio por filho
até a entrega, na mediana dos lotes de 1, 8 e 32, após a mudança foi de 8,280, 27,030 e 21,600 ms.
Isso inclui o agendamento e a criação nativa. Não separa o custo de
criar e juntar a thread. Nenhum pool foi introduzido.

O Windows ainda pode demorar até a próxima sondagem para observar dados
após ociosidade, além da granularidade do relógio. I/O sobreposto exigiria
trocar os pipes anônimos e manter o buffer vivo até concluir ou cancelar
a operação. No Linux, `pidfd` eliminaria sondagens de saída, mas exigiria
registrar cada filho e preservar a alternativa temporizada nos kernels
sem suporte. Medir rajadas e saída isolada antes de assumir esses custos.

Para reproduzir, compile [a fixture](../../scripts/bench_pipeline_idle.tn)
com `TN_TEST_OS_FAULTS=1` e o perfil acima. Use o auxiliar de
`crates/driver/tests/os_process.rs` que também é gerado pela matriz Linux.
Execute `python scripts/bench_pipeline_idle.py CHILD BINARIO --runs 10`.
O script aceita mais de um binário instrumentado e alterna a ordem.
Os contadores são excluídos de builds normais.

### Coleções e formatos

Mesmo perfil, cinco execuções no Windows. Medianas dos tempos e dos
percentis por participante.

- [ConcurrentMap](../../scripts/bench_collection_tail.tn) com
  `TN_PARALLEL_WORKERS=4`, uma chave, 131.072 operações e 25% de escritas.
  O p99 foi de 3,0 µs em leitura e 2,9 µs em atualização. Os p99 dos quatro
  participantes ficaram entre 2,7 e 3,3 µs. Todos concluíram sua faixa
  estática e o valor final foi 32.768. Isso não prova justiça do lock.
- No mesmo programa, quatro produtores contra um consumidor e a configuração
  inversa, com capacidade 1, tiveram p99 de 135 e 144 µs por operação
  do lado disputado. Os máximos individuais chegaram a dezenas de ms.
  [A fila pronta](../../scripts/bench_stdlib_p2.tn), com cinco argumentos
  auxiliares, levou 5,61 ms em 20 mil pares. A carga disputada inclui
  coleta e ordenação das amostras. Não comparar os totais como throughput.
- Ordenação estável, quatro argumentos auxiliares. Uma alocação comum
  ao comparador e outra para a permutação nas entradas desordenadas a
  partir de 256 elementos. Pelos dois vetores de índices de tamanho
  `usize`, o espaço adicional em x64 foi de 8, 64 e 256 KiB para 512,
  4.096 e 16.384 itens. Esse cálculo exclui o cabeçalho do alocador.
  Na maior entrada, 16,9 µs em ordem, 457,5 µs em ordem inversa e
  654 µs com empates. O [plano S2](../plans/self-hosting-s2-s6-subplan.md)
  separa a evolução de RawColumn do armazenamento proprietário de Array.
- [JSON](../../scripts/bench_serde_fields.tn), 20 mil registros de oito
  booleanos. Consultar cada chave levou 509 ns por registro e 16 alocações.
  O plano reutilizado levou 2.391 ns e 9 alocações. Codificar a struct
  levou 1.022 ns e 25 alocações. Reescrever uma árvore já pronta levou
  197 ns e escrever diretamente o esquema fixo levou 77 ns, ambos sem
  alocações no laço. O último caso usa chaves literais e só booleanos.
  Não cobre escapes, colisões ou validação de entrada. Mantivemos a
  verificação anterior ao callback e o despacho público existente.

Nenhuma tabela Unicode, ICU ou de fusos mudou. Mantém-se a
[matriz de conformidade](text-linux.md). Segmentação e YAML por blocos,
exportadores externos e coleções adicionais continuam condicionados à demanda.

### Regressões

`os_pipeline` passou com e sem GC em `-O0` e `-O2` nos dois sistemas.
`os_stress` passou nos quatro perfis no Linux via QEMU e em ambos os
modos de memória em `-O2` no Windows. O teste nativo de abandono,
cancelamento e expiração manteve 68 handles no Windows e 6 descritores
no Linux antes e depois. O Linux também verifica a máscara de escrita e
EOF de stderr. A imagem-base foi reutilizada.
