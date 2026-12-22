# Conformidade de texto e fusos em Linux

## Revisão 132 — segmentação incremental

A suíte de locale passou em 48 execuções no Windows e 96 em Linux x86-64
(Ubuntu 24.04.5, glibc 2.39 via QEMU). Em cada combinação de GC ligado ou
desligado e `-O0` ou `-O2`, foram 12 execuções no Windows e 12 por perfil
Linux, com ICU 74 e sem ICU. Os 11 programas comuns reutilizaram o mesmo
binário. O caso regional com ICU foi substituído pelo teste de indisponibilidade
no ambiente sem ICU. A verificação negativa do driver no Windows exige E1101
ao tentar alterar a fonte pelo estado da visita. O teste nativo simula falta
do provedor e verifica limites.

### Pico de memória no Windows

Mediana de três processos por célula com LLVM `-O2`, comparando a base
`b898653d` com esta revisão. A medida inclui o processo inteiro e o texto.
O [benchmark em TypedNative](../../scripts/bench_locale_segments.tn) repete
163.840 vezes o mesmo trecho UTF-8 de 64 bytes em pt-BR, totalizando 10 MiB.
A versão anterior executou somente o ramo `owned`, com o mesmo texto e
a mesma soma de comprimentos. Os valores são o pico do conjunto de trabalho
em MiB, amostrado por GetProcessMemoryInfo (PeakWorkingSetSize) a cada 2 ms.

| Modo | GC | Coleta anterior | Coleta atual | Visita completa | Primeiro intervalo |
| --- | --- | ---: | ---: | ---: | ---: |
| Palavras | sem | 186,87 | 106,82 | 16,57 | 16,56 |
| Palavras | com | 311,38 | 265,39 | 16,77 | 16,46 |
| Sentenças | sem | 129,21 | 49,21 | 16,52 | 16,55 |
| Sentenças | com | 174,90 | 94,91 | 16,70 | 16,59 |

Compile o programa com `tn build --backend llvm -O2 scripts/bench_locale_segments.tn -o bench.exe`
e repita acrescentando `--no-gc`. Execute, por exemplo, `bench.exe words ranges`.
O primeiro argumento seleciona `words` ou `sentences`, o segundo seleciona
`owned`, `ranges` ou `first`. A saída mostra segmentos, bytes cobertos e
alocações de `core.mem` durante a operação. Os percursos completos coincidiram
em 1.146.880 palavras (8.683.520 bytes) e 327.680 sentenças (10.485.760 bytes).
A visita registrou uma alocação, inclusive na parada após o primeiro item.
As alocações nativas da ICU e do cursor não entram nesse contador.

A coleta conta os segmentos e volta ao início para reservar exatamente o
array de strings. Isso troca a tabela de limites de 80 MiB por uma passagem
adicional. A visita usa uma única passagem e não materializa strings.
O resultado mede memória. Não estima ganhos de velocidade.

## Revisão 130 em 18/12/2026

O preparador incorpora os dez casos de protocolos e adaptadores e o teste de duração. A execução local passou em 300 casos por perfil de ICU, com os mesmos binários. A rodada complementar passou em 20 por perfil e incluiu segmentação de sentenças e palavras em tailandês, ausência de ICU, unidades, Latin-9 e projeção JSON.


O [workflow](../../.github/workflows/text-linux.yml) roda sob demanda e em pull requests que alteram as áreas monitoradas. Ele reutiliza os executáveis da matriz em dois ambientes de colação. O pacote de testes não precisa de Python ou Node no ambiente de execução.

## Como reproduzir

Em Linux x86-64, use o toolchain Rust do projeto, Clang, Python 3.10 ou mais recente, Node 26.14.0 com ICU 78.3 e CLDR 48.0 e Docker. O diretório de saída deve ser novo.

```sh
cargo build --locked -p driver --bin tn
python3 scripts/test_unicode_text.py
python3 scripts/test_text_linux.py --out target/text-linux
sh scripts/text_linux/docker.sh target/text-linux
```

O script Docker usa Ubuntu 24.04 e instala o pacote `libicu74` somente no contêiner descartável, entre as duas rodadas. Para executar em uma VM, copie o diretório de saída e rode `sh run.sh without-icu` sem o provedor visível ao carregador. Depois disponibilize a biblioteca e rode `sh run.sh with-icu`. As duas rodadas exigem glibc, `zic`, `timeout`, `cmp` e `diff`. O preparador aceita `--tn`, `--jobs` e `--target-triple` para compilação cruzada com Clang e sysroot compatíveis.

## Cobertura

- Os geradores de Unicode, locale e tzdb verificam a igualdade das tabelas sem reescrevê-las. O autoteste de tzdb valida 19 casos fixos.
- O [programa de referência](../../scripts/text_linux/reference.c) usa os dados de conformidade Unicode do repositório e as mesmas regras do [teste Python](../../scripts/test_unicode_text.py). Para os fusos, compara o runtime com `localtime_r` da glibc sobre a mesma edição IANA compilada por `zic`. Verifica o segundo anterior e o instante de cada transição tabelada, além do dia 15 de cada mês de 1850 a 2060, incluindo regras posteriores a 2038. Essa amostragem pode deixar de detectar uma transição ausente em ambas as extremidades de um intervalo curto.
- Os testes nativos independem do coletor e rodam em duas versões por ambiente, com detecção normal de SIMD e com `TN_REGEX_SCALAR`. A matriz pública TypedNative executa 63 programas comuns e um teste de colação por configuração. Com ICU, compara ordenação, caixa, acentos, equivalência canônica e regras regionais. Sem ICU, exige `CollationError.Unavailable` em duas chamadas e mantém as demais funcionalidades.
- A [referência Intl](../../scripts/test_locale.cjs) é gerada na máquina de compilação. O teste compara a saída completa de tempo relativo, duração, listas e plurais em sete regiões. A ICU do Node e o provedor de colação do Linux são independentes.

## Ampliação de 18/12/2026

O [preparador](../../scripts/test_text_linux.py) inclui 26 programas adicionais. A tabela conta os testes públicos antes de gerar a referência Intl e o caso específico sem ICU.

| Grupo | Antes | Agora |
| --- | ---: | ---: |
| [Operações de texto](../../crates/driver/tests/text_operations.rs) | 1 | 5 |
| [Texto básico, Unicode e regex](../../tests/text) | 19 | 25 |
| [Encoding](../../tests/layers) | 4 | 12 |
| [Datas](../../tests/date) | 1 | 9 |
| [Locale](../../crates/driver/tests/locale.rs) | 12 | 12 |
| Total | 37 | 63 |

O [executor](../../scripts/text_linux/run.sh) roda 63 programas comuns, incluindo a referência Intl, e um caso específico de colação. Dos 260 binários gerados, 252 são compartilhados e quatro são exclusivos de cada perfil. As saídas de `println` preservam a quebra de linha final. Nos casos que terminam com `print`, o preparador retira apenas a quebra editorial do arquivo de referência.

Com GC, [chars_gc](../../tests/text/chars_gc.tn) mantém as strings temporárias vivas apenas por meio dos iteradores guardados no heap. Sem GC esse programa é rejeitado com `E2005`. A [variante com posse explícita](../../scripts/text_linux/no_gc/chars_gc.tn) mantém o dono vivo enquanto percorre cada iterador, distribui 2.000 alocações entre as oito leituras e exige equilíbrio entre alocações e liberações. As duas versões usam a [mesma saída esperada](../../tests/text/chars_gc.expected).

### Resultado local em Linux x86-64

No QEMU com Ubuntu 24.04.5 e glibc 2.39, o mesmo pacote rodou primeiro sem ICU e depois com ICU 74.2. Com `TN_GC_THRESHOLD=1`, o [executor](../../scripts/text_linux/run.sh) comparou a saída de cada programa com a referência.

| Perfil | -O0 com GC | -O0 sem GC | -O2 com GC | -O2 sem GC | Total |
| --- | ---: | ---: | ---: | ---: | ---: |
| Sem ICU | 64/64 | 64/64 | 64/64 | 64/64 | 256/256 |
| ICU 74.2 | 64/64 | 64/64 | 64/64 | 64/64 | 256/256 |

As 512 execuções incluem 208 dos 26 programas adicionados. Em cada perfil as referências nativas SSE2 e escalar também passaram. Cada uma verificou 403.420 normalizações, 853 casos de grafemas, 1.944 de palavras e 917.546 offsets em 344 fusos da tzdb 2026f. A execução foi local, sem Docker ou GitHub Actions.

## Integração de 17/12/2026

Repetidas as 296 execuções da matriz de 16/12 em QEMU com glibc 2.39. Os perfis sem ICU e com ICU 74.2 passaram em `-O0` e `-O2`, com e sem GC, incluindo as referências nativas escalares e SSE2. A validação local usou o preparador e o executor do repositório. O serviço GitHub Actions e o Docker não foram executados.

Com [iteração de regex](../../tests/text/regex_each.tn), a matriz passou a incluir 16 programas de regex. Reutilizamos os 152 binários e acrescentamos as quatro compilações do novo teste. A rodada final passou em **304/304 execuções** (152 por perfil, 38 por modo). O preparador inclui automaticamente os arquivos `regex_*.tn` e confere a saída esperada.

## Validação de 16/12/2026

O pacote agora inclui quatro programas de codecs da Fase 60, inclusive [entrada incremental](../../tests/layers/alloc_encoding_phase60_streaming.tn), e os 15 programas de regex da [Fase 62](phase-62.md). Os testes exigem a saída esperada, além do status do processo. No teste nativo, um padrão sem grupos ativa o caminho rápido de uma classe ASCII. Outro confere offsets de duas capturas. Há 1.024 combinações de comprimento e alinhamento por padrão. A varredura de `\X` confere todas as fronteiras e o fim das 853 entradas de grafemas.

Os 152 executáveis TypedNative foram gerados com LLVM no Windows. O pacote rodou em QEMU x86-64, Linux 6.18.60, Ubuntu 24.04.5 e glibc 2.39. Cada perfil usa um dos dois testes de colação. O processo sem ICU não recebeu o diretório do provedor. O outro recebeu a ICU 74.2 via `LD_LIBRARY_PATH`.

| Perfil | -O0 com GC | -O0 sem GC | -O2 com GC | -O2 sem GC |
| --- | ---: | ---: | ---: | ---: |
| Sem ICU | 37/37 | 37/37 | 37/37 | 37/37 |
| Com ICU | 37/37 | 37/37 | 37/37 | 37/37 |

As 296 execuções TypedNative foram acompanhadas pelos testes nativos SSE2 e escalares de regex. Unicode, tzdb e Intl continuam usando os conjuntos de referência da rodada anterior. A execução local utilizou o pacote gerado pelo workflow, sem executar o serviço hospedado ou o Docker.

## Validação de 15/12/2026

Base local `a07997db`, compilação cruzada LLVM no Windows e execução em QEMU, Linux x86-64 6.18.60, Ubuntu 24.04.5 e glibc 2.39. A imagem não continha ICU no caminho padrão. Na segunda rodada, o carregador recebeu a pasta separada da ICU 74.2 via `LD_LIBRARY_PATH`. A automação de Docker e GitHub Actions não foi executada neste host.

| Perfil | -O0 com GC | -O0 sem GC | -O2 com GC | -O2 sem GC |
| --- | ---: | ---: | ---: | ---: |
| Sem ICU | 18/18 | 18/18 | 18/18 | 18/18 |
| Com ICU | 18/18 | 18/18 | 18/18 | 18/18 |

Foram 144 execuções de 76 binários. O comparador conferiu 3.381 resultados de Intl por configuração e perfil, totalizando 27.048. Em cada perfil, passaram 403.420 comparações de normalização Unicode 18.0.0, 853 casos de grafemas, 1.944 de palavras e 917.546 verificações de offset nos 344 fusos canônicos da tzdb 2026f. Uma saída esperada de normalização alterada na VM fez o teste falhar. A matriz passou novamente com a referência restaurada.
