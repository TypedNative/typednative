# std.log — levantamento para uso em aplicações e bibliotecas

17/12/2026 · Base local `332db9f1` · P0 integrado em `1c87148b`. P1 integrado em `e78a6f30`. P2 continua no backlog.

## P1 — serviços e ferramentas, revisão 125

Implementado em sequência sobre o commit `b12f2732`. O [manual](../../manual/09-stdlib.md#operation-context-and-multiple-destinations) traz os exemplos de uso e a [especificação](../plans/phase-50-core-standard-library.md#operational-logging-rev-125) define os contratos. A tabela do levantamento original abaixo é histórica.

| Incremento | Implementação e limites |
| --- | --- |
| Contexto | Identificadores de requisição, trace e span, operação, componente, versão, código e causa de erro usam as políticas de campos existentes. A duração monotônica em nanossegundos é independente do timestamp UTC. Duas tarefas mantêm seus próprios IDs após suspensão. |
| Destinos | `fanout` combina duas saídas e executa o construtor uma vez após consultar os filtros. Tenta as duas em ordem e preserva ambos os resultados. `structured` entrega o JSON já protegido, com o custo de analisar a linha. `typed_writer` mantém o erro específico da última escrita. |
| Configuração | `target` e cada ramo do par aceitam troca integral de regras validadas em tempo de execução. O aplicativo fornece o texto, inclusive uma fatia de um valor de ambiente ou TOML. A biblioteca não acessa essas fontes por conta própria. |
| Memória | `retain_bytes` limita a soma das capacidades de linha e caminho após entregas e erros. `history` limita quantidade e bytes de conteúdo e descarta os mais antigos. Esses limites não incluem metadados do alocador. |
| Concorrência | O produtor formata fora do mutex da fila. Só a admissão ordena as linhas. Um consumidor escreve sem manter o mutex. A aplicação escolhe onde executar o consumidor. Produtores em `parallel for` podem capturar a fila e o token com `try_offer` e `try_submit`. Quando falta espaço, a política `Wait` retorna `Full` nesse caminho. As versões com espera continuam sujeitas ao E4720. |
| Fila | Limites simultâneos em registros e bytes, incluindo a linha em escrita. Rejeição, descarte ou espera com notificação, deadline e cancelamento. Lotes por quantidade, bytes ou intervalo, escrita individual por linha, contadores, primeira falha persistente e barreira de entrega. `shutdown` fecha e espera um consumidor ativo. Para drenar localmente, usar `close` e `run`. |
| Arquivos | Rotação por tamanho ou tempo, reabertura e retenção por quantidade, idade e bytes. Usa `Dir` e renomeação sem substituição. Só rastreia arquivos gerados por esta instância, em diretório de escritor único. Um registro grande fica inteiro. Não há varredura de arquivos antigos no reinício. |
| Volume | `volume` aplica amostragem determinística e cota por janela, categoria ou evento, com teto de chaves e comprimento. `take_summary` separa filtragem, entrega, falha e causas de supressão. Não emite recursivamente. |

### Verificação do P1

- Windows x64 LLVM, `cargo test --offline -p driver --test log`. Quatro testes Rust executam os três programas em `-O0` e `-O2`, com GC sob `TN_GC_THRESHOLD=1` e sem GC com balanço de alocações. Os 12 casos passaram. Os [casos do P1](../../crates/driver/tests/log_p1.tn) incluem pressão, cancelamento, prazos, falha de escrita, troca inválida de regras, rotação, colisão de nomes e contadores.
- Rev126, Windows x64 LLVM. Os 12 casos passaram com produtores em `parallel for`, 128 linhas entregues, cancelamento compartilhado e rejeição imediata por falta de espaço em fila `Wait`. A [regressão do compilador](../../crates/driver/tests/log.rs) verifica os mesmos diagnósticos no despacho normal e com `TN_PARALLEL_SERIAL=1`. Receptores homônimos, outros argumentos e fechamento permanecem sujeitos ao E4701. Espera e I/O permanecem sujeitos ao E4720.
- Teste local de CLI e HTTP com `-O0 --no-gc`. Uma requisição GET a `/ready` em loopback emitiu o mesmo evento no stderr e em memória em JSON, com ID e duração. As declarações nativas de espera foram compartilhadas em `std.sync` para permitir importar log e HTTP juntos. O teste expôs também conflitos de empréstimo anteriores no módulo HTTP. As correções encurtam a vida de views do método e do domínio, indexam os parâmetros da rota pelo proprietário e montam a URL antes de substituir o destino do redirecionamento. A regressão `cargo test --offline -p driver --test http_builder` também passou.
- Os dois exemplos do manual passaram em `tn check`. O [executor Linux em QEMU](data-linux.md) validou os três programas de log nos quatro modos após a correção da cópia de campos em contexto filho. A [matriz com disco cheio](data-linux.md#disco-cheio-no-qemu) validou posteriormente escrita, flush, fila, rotação e recuperação com falta real de espaço.

### Medição da fila e do buffer

[Programa de medição](../../scripts/bench_log_queue.tn) em LLVM `-O2` no Windows. Cinco execuções por modo, cada uma com uma rodada de aquecimento e cinco amostras válidas. A mediana de 25 amostras inclui criação e join de um worker e dois produtores oferecendo 2.048 linhas de cinco bytes cada um. A drenagem ocorre depois do trecho cronometrado e verifica os bytes, as entregas e os lotes. Não é uma medição de vazão de disco.

| Modo | Admissão de 4.096 linhas | Aquisição acumulada do mutex por admissão | Alocações em 1.000 emissões com buffer reutilizado |
| --- | ---: | ---: | ---: |
| GC | 1,912 ms | 403 ns | 0 |
| Sem GC | 1,182 ms | 208 ns | 0 |

A aquisição inclui o relógio, a verificação de cancelamento e o prazo. Os tempos dos produtores se sobrepõem. O contador de alocações mede separadamente 1.000 eventos já construídos com máscara, destino de contagem e limite de retenção de 384 bytes. A fila precisa possuir suas próprias linhas e aloca nesse caminho. O teste não mede latência de um consumidor remoto ou bloqueio em disco.

## Emissão de registros prontos após o lazy — 17/12/2026

A [correção](../../crates/resolve/src/std_log.tn) agrupa o membro JSON de nível em uma escrita e a chave de fechamento e o LF em outra. Para os literais estáticos de UTF-8, `append_literal` usa a cópia direta de `alloc.string`. Se faltar capacidade, o crescimento continua a cargo de `String`. As mensagens, categorias, chaves e valores textuais do usuário passam pelo escape de `std.json`. A API pública permanece igual.

### Investigação

O ganho veio da redução de verificações de capacidade e chamadas de escrita no caminho comum. Os experimentos não isolam uma causa única para a variação anterior de 3,8% a 4,9%. Em uma primeira comparação a base recompilada de `ac848a03` variou especialmente com GC. Na comparação final abaixo o resultado da correção ficou abaixo tanto das duas bases recompiladas como dos 226,92 e 221,42 ns históricos.

- Repor apenas o cabeçalho antigo dentro de `format_record` elevou a mediana de 236,68 para 251,60 ns com GC e de 232,49 para 260,31 ns sem GC. Mantivemos o cabeçalho compartilhado.
- Agrupar as escritas do nível e do fim de linha reduziu de 235,28 para 224,72 ns com GC e de 232,92 para 224,60 ns sem GC.
- Evitar o buffer de caminhos trouxe menos de 1 ns sem GC e piorou o registro protegido nessa configuração. Descartamos essa variante.
- Copiar diretamente os literais do cabeçalho e do fim da linha ajudou no registro comum. Estender a cópia à pontuação usada na visita dos campos melhorou também o registro protegido nos dois modos.

### Resultados

Windows x64, LLVM `-O2`, [mesmo programa](../../scripts/bench_log_lazy.tn) sem mudança, destino de contagem em memória. Cada comparação usa `python scripts/bench_log.py ANTES DEPOIS --context`. A ordem dos processos alterna, com aquecimento e 27 amostras de 10.000 chamadas por cenário. Recompilamos os módulos de log e JSON de cada revisão mantendo o restante do ambiente. Tempos em ns por chamada na comparação com `d8db8388`.

| Cenário | Com GC, antes → depois | Sem GC, antes → depois | Alocações antes → depois |
| --- | ---: | ---: | ---: |
| Registro pronto | 232,17 → 209,64 | 233,26 → 212,13 | 0 → 0 |
| Pronto com máscara e limite | 310,71 → 281,25 | 317,46 → 283,58 | 0 → 0 |
| Lazy aceito | 787,43 → 769,95 | 532,51 → 517,16 | 6 → 6 |
| Construção antes do filtro | 518,80 → 525,17 | 298,07 → 297,58 | 6 → 6 |
| Filtrado, closure inline | 47,63 → 47,74 | 39,43 → 39,63 | 1 → 1 |
| Filtrado, closure reutilizada | 12,37 → 12,36 | 12,51 → 13,15 | 0 → 0 |

Em comparação pareada separada com `ac848a03`, anterior às otimizações de lazy, o registro pronto passou de 223,00 para 210,23 ns com GC e de 220,34 para 212,76 ns sem GC. O registro simples manteve 114 bytes, o protegido 117. A pequena variação nos casos filtrados ocorre antes de a formatação ser chamada.

Com a ordem inicial dos binários invertida, a emissão simples passou de 236,48 para 211,11 ns com GC e de 229,75 para 211,91 ns sem GC contra `d8db8388`. A comparação invertida contra `ac848a03` também confirmou o ganho, de 226,53 para 211,09 ns com GC e de 221,46 para 214,13 ns sem GC.

Validação por `cargo test --offline -p driver --test log` em Windows LLVM. Os quatro testes passaram, cada um executando os dois programas com ou sem GC em `-O0` ou `-O2`. A [regressão](../../crates/driver/tests/log_p0.tn) verifica os cinco níveis, Off, o limite exato com LF, a rejeição um byte abaixo e o crescimento no fechamento de uma linha de 257 bytes.

## Construção dos campos de lazy — revisão 124

Base `ac848a03`, Windows x64, Ryzen 7 7800X3D, LLVM `-O2`. A medição de `mem.alloc_count()` entre as chamadas do construtor no programa sem GC encontrou 1 alocação em `message`, mais 5 em `text("path", "/health")`, 3 em `put("status", 200)` e 2 em `put("cached", true)`. Isoladamente, converter uma chave por `string_view(...).to_string()` custou 2, o inteiro custou 1 e o booleano 0.

A reserva inicial para quatro membros economiza o crescimento ao inserir o primeiro campo, com mais capacidade ociosa para mensagens vazias. A cópia UTF-8 direta economiza uma alocação por chave e por valor textual. Permanecem seis alocações no registro proprietário deste ensaio, uma para o array, três para as chaves, uma para o texto e uma para os dígitos. O retorno de `lazy` pelo construtor continua sendo um `LogRecord` independente, que também pode ser criado antes da emissão.

### Comparação com o mesmo programa

[Programa original](../../scripts/bench_log_lazy.tn) inalterado nos dois lados. A [ferramenta](../../scripts/bench_log.py) alterna os binários, descarta o aquecimento e calcula a mediana de 27 amostras com 10.000 chamadas por cenário. Tempos em ns por chamada. O destino conta bytes em memória, sem I/O. Medições com as compilações encerradas.

| Cenário | Com GC, antes → depois | Sem GC, antes → depois | Alocações |
| --- | ---: | ---: | ---: |
| Lazy aceito | 1.234,98 → 792,62 | 734,53 → 519,72 | 11 → 6 |
| Construção antes do filtro | 973,44 → 525,81 | 493,28 → 291,85 | 11 → 6 |
| Filtrado, closure inline | 42,23 → 47,90 | 38,79 → 38,91 | 1 → 1 |
| Filtrado, closure reutilizada | 12,14 → 12,12 | 12,37 → 12,39 | 0 → 0 |
| Registro pronto | 226,92 → 235,62 | 221,42 → 232,35 | 0 → 0 |
| Registro pronto protegido | 335,04 → 309,67 | 330,85 → 313,62 | 0 → 0 |

O lazy aceito levou 35,8% menos tempo com GC e 29,2% menos sem GC. O registro pronto simples ficou 3,8% e 4,9% mais lento, respectivamente. A closure criada no laço e filtrada com GC também ficou mais lenta. A versão protegida melhorou. Uma primeira execução mostrou as mesmas direções para esses casos.

### Variante com campos escalares

[`log.lazy_fields`](../../manual/09-stdlib.md#deferred-scalar-log-fields) escreve diretamente na linha local. O callback reutilizado devolve um array fixo. A mensagem já está disponível antes do filtro. A chamada é uma função de módulo porque nesta versão os métodos de instância não aceitam o argumento constante explícito de comprimento. Campos herdados ou políticas que exigem inspeção usam o caminho proprietário. Linhas acima da capacidade local, closures, destinos e o próprio código do callback podem alocar.

Em outra comparação pareada com a mesma base, substituindo apenas a construção lazy aceita, o tempo caiu de 1.219,66 para **223,14 ns** com GC (−81,7%) e de 746,92 para **230,03 ns** sem GC (−69,2%). As alocações caíram de **11 para 0** nos dois casos. A saída continua com 114 bytes e a regressão compara os bytes com o registro proprietário, inclusive com políticas.

Para repetir, compile o original na base e na revisão nova, depois uma cópia com o diff abaixo na revisão nova. Use `tn build -O2 ARQUIVO -o SAÍDA` e repita com `--no-gc`. Compare cada par do mesmo modo com `python scripts/bench_log.py BASE CANDIDATO --context`.

```diff
--- a/scripts/bench_log_lazy.tn
+++ b/scripts/bench_log_lazy.tn
@@ -21,4 +21,9 @@
 }

+function scalar_payload(): [log.Field; 3] {
+    built += 1;
+    return [log.Field.Text("path", "/health"), log.Field.Int("status", 200), log.Field.Bool("cached", true)];
+}
+
 function sample(mode: i32): i32 {
     let logger = log.to(Counter(0, 0)).json_lines();
@@ -28,4 +33,5 @@
     built = 0;
     let make = () => payload();
+    let make_fields = () => scalar_payload();
     let n: usize = 10000;
     let before = mem.alloc_count();
@@ -43,5 +49,5 @@
             try logger.emit(protected, .Info, ready) else { return 6; };
         } else {
-            try logger.lazy(ctx, .Info, make) else { return 7; };
+            try log.lazy_fields<Counter, 3>(write logger, ctx, .Info, "request", make_fields) else { return 7; };
         }
     }
```

Validação em Windows LLVM com GC e sem GC em `-O0` e `-O2` pelo driver. Os dois programas de log e o de conversões explícitas passaram nas quatro configurações. O exemplo do manual passou em `tn check`.

```powershell
cargo test --offline -p driver --test log
cargo test --offline -p driver --test typed_serde explicit_json_and_toml_conversions_run_in_both_allocation_modes
```

## Emissão contextual e buffers reutilizáveis — revisão 123

A [implementação](../../crates/resolve/src/std_log.tn) usa 256 bytes locais para a linha e 128 para o caminho dos campos em cada chamada síncrona de `emit` ou `lazy`. Os dois espaços são independentes por chamada. O alocador padrão assume o crescimento quando necessário, inclusive para textos com escapes. O destino continua recebendo apenas a linha completa emprestada. O layout de `Logger` e o contrato de `Sink` foram preservados.

O [buffer explícito](../../manual/09-stdlib.md#reusing-contextual-log-buffers) permite manter capacidade entre registros. `emit_into` e `lazy_into` limpam o estado de formatação mesmo após uma rejeição. A capacidade continua disponível até o descarte. Uma linha excepcionalmente grande pode reter memória por esse período. A proteção de campos compara a folha sem empilhá-la, guarda somente os nomes dos contêineres e mantém a semântica de caminhos através de arrays. Sem atributos herdados nem regras de percurso, o renderizador chama o escritor de objetos JSON diretamente. O formatador ISO de `std.date` acrescenta a data à linha sem construir uma string intermediária.

### Comparação com o P0

Windows x64, Ryzen 7 7800X3D, LLVM `-O2`. Binários de referência gerados com o P0 de `1c87148b` antes de alterar o logger. O [programa contextual](../../scripts/bench_log_lazy.tn) foi idêntico nas duas compilações. A mediana de 27 amostras por cenário exclui uma rodada de aquecimento por processo. Cada amostra executa 10.000 chamadas com um destino de contagem em memória. O [comparador](../../scripts/bench_log.py) alterna a ordem dos processos. O número de bytes por evento permaneceu em 114 para o registro comum e 117 para o protegido.

| Cenário | Com GC, ns antes → depois | Sem GC, ns antes → depois | Alocações por chamada |
| --- | ---: | ---: | ---: |
| Registro pronto | 578,36 → 259,98 | 418,05 → 242,70 | 2 → 0 |
| Registro pronto com máscara e limite | 598,46 → 341,57 | 443,71 → 301,12 | 4 → 0 |
| Lazy aceito com construção de campos | 1.560,64 → 1.259,08 | 922,51 → 767,00 | 13 → 11 |
| Filtrado com campos antecipados | 1.022,68 → 985,68 | 495,20 → 505,90 | 11 → 11 |
| Filtrado com callback inline | 47,88 → 45,85 | 38,92 → 39,18 | 1 → 1 |
| Filtrado com callback reutilizado | 12,37 → 12,35 | 12,55 → 12,34 | 0 → 0 |

Para repetir, compilar `scripts/bench_log_lazy.tn` com cada versão do compilador, usando o mesmo modo de GC e `-O2`. Rodar `python scripts/bench_log.py ANTES DEPOIS --context`. As 11 alocações restantes no evento lazy aceito vêm da construção do registro com três campos. O custo de construir campos, a retenção de linhas pelo destino e o custo de I/O estão fora da garantia de reaproveitamento.

### Comparação adicional com buffer do chamador

Em uma segunda série pareada, uma cópia temporária do mesmo programa criou `let write buf = log.buffer();` antes de `let ready = payload();`. As únicas outras mudanças foram trocar `logger.emit(` e `logger.lazy(` por `logger.emit_into(write buf, ` e `logger.lazy_into(write buf, `. Ambos os binários usaram a revisão 123. Os dois modos mantiveram zero alocações de formatação nos registros prontos.

| Cenário | Com GC, local → explícito (ns) | Sem GC, local → explícito (ns) |
| --- | ---: | ---: |
| Registro pronto | 260,90 → 203,70 | 242,93 → 234,46 |
| Registro protegido | 340,20 → 277,34 | 299,25 → 281,64 |
| Lazy aceito | 1.279,37 → 1.260,38 | 766,63 → 796,80 |
| Lazy filtrado com callback reutilizado | 12,40 → 30,38 | 12,38 → 50,23 |

Preferir as chamadas habituais para registros curtos ou frequentemente filtrados. Quando linhas grandes se repetem, o buffer explícito permite evitar realocações após o primeiro crescimento. A diferença de tempo depende do perfil de uso. Os dados acima não medem contenção nem acesso ao disco.

### Validação

- `cargo test --offline -p driver --test log` passou nas quatro configurações de GC e otimização. Cada configuração executou a suíte anterior e [os casos de contexto e buffers](../../crates/driver/tests/log_p0.tn). Sem GC, a contagem de alocações e liberações ficou em equilíbrio.
- As regressões verificam contagem de alocações, saída com e sem máscara, timestamp, crescimento de linha e caminho, reuso sem alocar após o crescimento, recuperação após erros de política e escrita e avaliação lazy.
- O [teste de formatação de data](../../tests/date/format.tn) reproduziu a saída esperada em `-O0` e `-O2`, com e sem GC. O exemplo do manual rodou em `-O0 --no-gc`. O verificador de status e seu autoteste passaram. Esta rodada usou Windows.

## P0 implementado em 17/12/2026

A [revisão 122](../plans/phase-50-core-standard-library.md#synchronous-logging-rev-122) preserva as assinaturas de `Logger<S>`, `Fields`, `Sink` e `LogError`. O [manual](../../manual/09-stdlib.md#context-categories-and-deferred-fields) mostra as chamadas e os padrões. A seção de levantamento abaixo descreve a base anterior.

1. `log.context("net")`, `child("http")`, `log.message(...).named(...)` e `logger.emit` separam o evento do destino. Um filho recebe uma cópia dos atributos e das regras do pai. Reutilizar o contexto evita repetir essa cópia.
2. `filter`, `enabled_for` e `lazy` usam a categoria mais específica, com desempate pela última declaração. O callback só roda se o evento passar no filtro.
3. `protect`, `allow`, `duplicates`, `non_finite`, `max_fields`, `max_depth` e `max_bytes` controlam a saída estruturada. Os limites incluem zero. A máscara aplica-se às chaves e caminhos configurados, inclusive dentro de arrays. A mensagem livre fica sob responsabilidade do chamador. O limite de bytes rejeita a linha completa antes do destino e não limita o espaço temporário do renderizador.
4. `Delivery` distingue filtragem de escrita aceita. `RecordError` informa a política que impediu o envio ou preserva o erro de destino. `flush` requer `Writer` e `Flush`. O logger não repete uma escrita após falha parcial e não sincroniza arquivos automaticamente.

### Medição

Windows x64, Ryzen 7 7800X3D, LLVM `-O2`, com e sem GC. O executável anterior foi compilado antes das edições da biblioteca. O [programa comum](../../scripts/bench_log.tn) é idêntico nos dois lados. Um destino soma linhas e bytes sem gravar em disco. O [programa contextual](../../scripts/bench_log_lazy.tn) mede a API nova separadamente. Os campos são `path`, `status` e `cached`. Um evento protegido mascara `path` e limita a linha a 1.024 bytes. A configuração dos loggers, os contextos e os valores reutilizados ficam fora do intervalo cronometrado.

O [comparador](../../scripts/bench_log.py) alterna a ordem dos binários em três rodadas. Cada processo faz um aquecimento e nove amostras por cenário. A tabela mostra a mediana das 27 amostras em nanossegundos por chamada e alocações do TypedNative por chamada. Cada amostra tem 10.000 chamadas, ou um milhão para o filtro simples e a guarda manual. Variações pequenas, especialmente menores que um nanossegundo, dependem do código gerado para o laço. O ensaio não mede contenção, durabilidade nem latência de disco.

| API existente | GC antes → depois | Sem GC antes → depois | Alocações antes → depois |
| --- | ---: | ---: | ---: |
| Debug filtrado | 0,61 → 0,61 | 0,63 → 0,62 | 0 → 0 |
| Debug com três campos construídos antes do filtro | 953,85 → 964,38 | 472,81 → 475,48 | 11 → 11 |
| Guarda manual pelo nível | 0,41 → 0,82 | 0,42 → 0,82 | 0 → 0 |
| Texto simples | 180,89 → 150,46 | 77,25 → 52,46 | 2 → 1 |
| JSON com campos reutilizados | 267,21 → 263,32 | 188,74 → 188,69 | 1 → 1 |
| JSON com campos novos | 1.250,27 → 1.249,19 | 663,42 → 658,93 | 12 → 12 |
| JSON com campos reutilizados e timestamp | 944,47 → 953,47 | 471,45 → 477,64 | 7 → 7 |

| API contextual | GC | Sem GC | Alocações |
| --- | ---: | ---: | ---: |
| Filtrado com construção antecipada | 989,83 | 504,43 | 11 |
| Filtrado com callback inline | 46,67 | 39,57 | 1 |
| Filtrado com callback reutilizado | 12,28 | 12,52 | 0 |
| Aceito com registro reutilizado | 588,65 | 420,53 | 2 |
| Aceito com máscara e limite de bytes | 609,58 | 450,31 | 4 |
| Aceito com construção lazy | 1.547,50 | 946,24 | 13 |

A mensagem simples deixou de construir um array vazio de campos. O tempo caiu 16,8% com GC e 32,1% sem GC. A construção sob demanda evita converter os campos se o nível estiver desabilitado. Só a versão com callback reutilizado zerou as alocações das duas variantes lazy medidas. A guarda manual continua mais barata quando basta testar o nível. O JSON legado com timestamp ficou cerca de 1% mais lento nesta execução. As medições individuais variaram entre rodadas.

Registros contextuais aceitos incluem a categoria, percorrem as políticas e usam armazenamento temporário para o caminho dos campos. A saída reutilizada passou de 92 bytes no JSON antigo para 114 bytes com categoria e 117 com máscara. A revisão 123 acima trata dos custos de linha e caminho medidos nessa etapa.

### Reprodução e verificação

Compilar `scripts/bench_log.tn` com o compilador anterior e o atual e `scripts/bench_log_lazy.tn` com o atual. Usar `tn build -O2 ARQUIVO -o SAÍDA` para os três, repetindo com `--no-gc` para o outro conjunto. Comparar binários de um mesmo modo com `python scripts/bench_log.py ANTES DEPOIS --lazy CONTEXTO`. O comparador não recompila os programas.

No Windows, `cargo test --offline -p driver --test log` passou em quatro configurações de LLVM, com e sem GC em `-O0` e `-O2`. Cada configuração executou [a suíte anterior](../../crates/driver/tests/log_cases.tn) e [a nova](../../crates/driver/tests/log_p0.tn). As execuções novas sem GC exigem contagem não nula de alocações e liberações em equilíbrio. O exemplo do manual passou em `tn check`. Uma chamada de `flush()` em `log.memory()` foi rejeitada com E2801. O executor Linux passou a incluir o novo programa. A matriz Linux não foi executada nesta rodada.

## Levantamento anterior ao P0

**Recomendação.** Começar pelo registro estruturado antes da formatação, pela avaliação sob demanda e pelo tratamento de dados sensíveis e falhas. Isso permite usar o mesmo evento em texto e JSON, com filtros e contexto, sem analisar a linha pronta. Fila, rotação e exportadores podem vir depois, conforme os consumidores.

P0 indica a base que recomendo para ampliar o módulo. P1 cobre operação de serviços e CLI. P2 depende de demanda ou de medições. Não encontrei nesta revisão estática um defeito crítico reproduzido que impeça o uso síncrono atual.

### O que existia em `332db9f1`

| Recurso | Comportamento atual | Limite observado |
| --- | --- | --- |
| [Níveis e métodos](../../crates/resolve/src/std_log.tn) | `Trace`, `Debug`, `Info` por padrão, `Warn`, `Error`, `Off`. Atalhos, `event`, `record`, `record_slice`, `level` e `enabled`. | Um limiar por logger. O chamador precisa proteger a construção de argumentos caros. |
| [Campos](../../crates/resolve/src/std_log.tn) | `fields().text(...).put(...)`, valores `ToJson`, estruturas aninhadas e ordem de inserção. O objeto `fields` separa os nomes do usuário dos metadados. | Chaves copiadas e valores convertidos antes de `record`. Duplicatas são preservadas. A [conversão padrão](../../crates/resolve/src/std_json.tn#L1985) transforma floats não finitos em `null`. |
| [Formatação](../../crates/resolve/src/std_log.tn) | Texto com mensagem entre aspas ou JSON Lines, timestamp UTC ISO opcional, escape de caracteres de controle e LF final. | O renderizador cria uma `String` com capacidade inicial de 128 bytes por emissão. O timestamp usa outra string. A capacidade inicial não limita o tamanho da linha. |
| [Destinos](../../crates/resolve/src/std_log.tn) | Memória, stderr, arquivo em append relativo a `fs.Dir`, writer com `fs.OsError` e `Sink` personalizado. Stdout já é possível com `log.writer(ctx.stdio.stdout())`. | `Sink.emit` recebe a linha pronta emprestada. Para retê-la é preciso copiar. A memória cresce até o chamador limpar o buffer. |
| [Erros](../../crates/resolve/src/std_log.tn) | `Result` com `Rejected`, `Timestamp`, `DepthLimit`, `WriteZero` e `Io`. `write_all` completa escritas curtas. | Um writer que falha pode já ter gravado um prefixo. Filtrar e emitir com sucesso retornam `Ok`. Não há confirmação de persistência. |
| [Concorrência](../../manual/09-stdlib.md#logging) | `shared()` usa `Shared<Logger<S>, Mutex>`. Há serialização entre produtores que usam a mesma instância. | A seção crítica inclui formatação e I/O. Reentrar pelo mesmo mutex pode bloquear. Loggers independentes não se coordenam. O buffer proprietário de memória tem restrições entre workers. |

O [teste do driver](../../crates/driver/tests/log.rs) verifica quatro combinações de GC e otimização. A [fixture](../../crates/driver/tests/log_cases.tn) cobre filtragem simples sem alocar, formatos, campos, timestamp, rejeição, erro de I/O, append e concorrência. A saída concorrente exige 64 registros completos sem repetição, em qualquer ordem. Há [resultados anteriores em Linux](data-linux.md) e um [executor automatizado](../../scripts/data_linux/run.sh). Essa evidência é histórica. Este levantamento não executou testes nem mediu desempenho.

### P0 — contrato do evento e entrega síncrona

| Ordem | Entrega | Critério de aceitação |
| --- | --- | --- |
| 1 | **Evento estruturado e contexto.** Separar metadados, mensagem e atributos do formato final. Distinguir categoria estável, como `net.http`, de nome de evento, como `request.completed`. Permitir campos fixos por serviço e campos por operação. | Um contexto filho reutiliza o destino e preserva o pai. Não reabre o arquivo, não duplica o mutex e não deixa campos de uma requisição aparecerem em outra. Campos opcionais ausentes preservam o formato antigo. |
| 2 | **Filtro antecipado e custo sob demanda.** Limiar global e por categoria, correspondência por segmentos, regra mais específica e `Off`. Consultar nível e categoria antes de construir mensagem, ler relógio ou converter campos. | Uma função de construção com contador é chamada zero vezes quando filtrada e no máximo uma quando aceita, mesmo com vários destinos. Medir alocações do próprio callback com e sem capturas. `net.http` abrange `net.http.client` e exclui `net.http2`. |
| 3 | **Política de campos e limites.** Omissão ou máscara explícita por campo e caminho aninhado, com lista de permissões opcional. Definir colisão entre contexto e evento, chaves repetidas, valores não finitos, profundidade, número de campos e bytes por linha. | Preservar o modo atual por padrão. Oferecer rejeição estrita e precedência explícita no modo novo. Aplicar a proteção a todas as ocorrências antes de qualquer saída ou fila. Nunca truncar JSON serializado byte a byte. Distinguir limite de saída de limite de memória durante a conversão. |
| 4 | **Entrega, erros e flush.** Distinguir uma linha aceita, escrita, descarregada e sincronizada com o arquivo. Manter erros observáveis. Expor `flush` quando o destino oferecer essa capacidade. | Preservar os sinks existentes que só implementam `emit`. Simular escritas curtas, zero, falha após prefixo e falha no flush. Evitar reenviar automaticamente uma linha parcialmente escrita. Um erro de formatação não chama o destino. |

### Decisões de compatibilidade

- Preservar os construtores atuais e as chamadas simples. Usar configuração fluente com enums para alternativas exclusivas. Evitar séries de booleanos posicionais e combinações de métodos para cada formato, nível e destino.
- Manter o contrato público de `Logger<S>`, `Fields`, `Sink` e `LogError`. Novos campos obrigatórios em structs públicas, métodos obrigatórios em interfaces e variantes em enums com `match` exaustivo exigem análise de compatibilidade. Preferir adaptadores e tipos adicionais.
- Começar com uma representação interna emprestada e síncrona. Expor uma interface estruturada complementar quando um segundo consumidor precisar dela. Na passagem para outra thread, transferir dados proprietários ou uma linha já formatada.
- Uma política por chave não alcança texto livre. Evitar incluir credenciais, cookies, cabeçalhos ou corpos completos em mensagens. Tratar dados sensíveis antes de copiar, quando a API permitir. Não prometer que um valor já criado pelo chamador desapareceu da memória.
- Deixar o aplicativo escolher destinos, filtros e autoridades. Bibliotecas recebem uma dependência explícita. Manter diagnóstico em stderr e saída de dados de CLI em stdout por padrão de uso.

## P1 — levantamento original para serviços e ferramentas

| Área | Recursos propostos | Decisão ou teste necessário |
| --- | --- | --- |
| Contexto por operação | Identificador de requisição, operação, componente, versão, código de erro, causa e duração. Aceitar `trace_id` e `span_id` opcionais. | Contexto explícito por tarefa, incluindo após suspensão. Preservar a identidade em trabalho concorrente e evitar estado global ou local de thread como única fonte. Tempo civil para registro e monotônico para duração. |
| Formatos e destinos | Texto no terminal e JSON Lines em arquivo a partir do mesmo evento. Filtro por saída, formato configurável, adaptador estruturado e escritor com erros próprios. | Considerar a união dos filtros antes de construir o evento. Definir se uma falha interrompe a entrega ou permite tentar os demais. Identificar qual destino falhou. Evitar chamar código do usuário sob um lock global. |
| Configuração | Regras explícitas por categoria, parsing opcional de ambiente ou TOML pela aplicação, validação e troca de configuração em execução. | Regra inválida mantém a configuração anterior. Definir precedência. Preservar a API com capacidades, sem leitura implícita de ambiente na importação. |
| Memória e custo | Reusar buffers com limite de capacidade retida, aproveitar campos escalares sem montar uma árvore JSON completa quando vantajoso, oferecer memória limitada para diagnóstico. | Medir alocações por evento e retenção após uma mensagem muito grande. Um buffer compartilhado não pode ser reutilizado enquanto outro consumidor ainda o lê. |
| Concorrência | Medir tempo sob o mutex. Avaliar formatação por produtor e escrita serializada, ou um consumidor dedicado. | Definir se a ordem garantida é a de admissão ou de escrita. Verificar descarte único, reentrância, ausência de mistura de linhas e progresso com leitor lento. |
| Fila opcional | Fila limitada por registros e bytes. Política explícita para rejeitar, descartar ou esperar com deadline e cancelamento. Lotes por bytes, quantidade ou intervalo. | Distinguir admissão de entrega. Reportar fila cheia, volume descartado, falhas do worker e profundidade. `flush` funciona como barreira. Encerramento interrompe admissões e drena com prazo. Cancelar a espera não desfaz I/O já iniciado. |
| Arquivos | Rotação por tamanho ou período, reabertura externa e retenção por quantidade, idade ou bytes. | Restringir a limpeza a arquivos pertencentes à política e ao diretório autorizado. Testar colisões de nome, falha de renomeação, falta de espaço e recuperação em Windows e Linux. Definir o destino de um registro maior que o limite. |
| Controle de volume | Limite por categoria ou evento, amostragem opcional e resumo das supressões. | Limitar também o número de chaves usadas pelo controle. Contabilizar filtrados, descartados e falhos separadamente. Não gerar logs recursivos para relatar falha do próprio logger. |

### Sequência de integração

1. Entregar o núcleo síncrono, mantendo os testes de compatibilidade e uma medição inicial.
2. Usar o núcleo na CLI e em uma requisição HTTP com contexto explícito. Integrar múltiplos destinos e medição de falhas.
3. Se o gargalo for formatação, ajustar os buffers. Se for espera pelo destino, testar a fila limitada. A rotação é independente dessas duas otimizações.
4. [std.tracing](../../crates/resolve/src/std_tracing.tn) implementa a correlação explícita e o ciclo de vida de spans. A emissão local independe de exportador remoto.

## P2 — extensões sob demanda

- Localização automática no ponto de chamada, nome do módulo, função, arquivo, linha e stack trace. Começar com metadados explícitos. Avaliar suporte do compilador só se houver demanda recorrente.
- Templates verificados em compilação, geração de código por evento e eliminação de chamadas por nível de build. Medir primeiro o custo das APIs normais e preservar efeitos observáveis dos argumentos.
- Cores em terminal, hora local configurável, logfmt, integração com syslog, journald e Windows Event Log. Colocar integrações de plataforma em adaptadores.
- Compressão de arquivos rotacionados, coordenação multiprocesso, persistência local de filas e entrega remota. Definir garantias de recuperação antes de assumir essas responsabilidades.
- Exportadores OTLP, envio por HTTP, retries e credenciais pertencem a pacotes de integração. Um log de auditoria com requisitos próprios de durabilidade e integridade merece contrato separado.

## Fronteiras e reaproveitamento

| Componente | Responsabilidade |
| --- | --- |
| `std.log` | Evento pontual, severidade, contexto recebido, filtragem, proteção dos campos, formatação e resultado da entrega. O nível `Trace` continua sendo um nível de log. |
| `std.tracing` | Criação e término de spans, relação pai e filho e propagação explícita de contexto. A amostragem fica para uma etapa futura. O uso isolado de `std.log` continua disponível. |
| Futuro `std.metrics` | Contadores, histogramas, agregação e exportação. O logger pode expor estatísticas simples sem depender do módulo de métricas. |
| [I/O e sistema de arquivos](../../crates/resolve/src/stdlib.rs) | `Writer` e `Flush` já são capacidades distintas. `File.flush` não sincroniza o disco. [sync_data e sync_all](../../crates/resolve/src/stdlib.rs) são operações separadas. `BufWriter` usa um tipo de erro diferente do aceito atualmente por `log.writer`. |
| [Channel](../../crates/resolve/src/stdlib.rs) | Já oferece envio recuperável e espera cancelável. Antes de usá-lo para logs, provar a transferência de proprietários entre workers, o compartilhamento pelos produtores e o limite agregado de bytes. Capacidade em itens sozinha não resolve esses requisitos. |

## Validação antes de promover a API

1. Preservar saídas atuais byte a byte. Testar Unicode, controles, CRLF, campos aninhados, duplicatas, nomes reservados, floats não finitos e limites exatos. Usar relógio controlável em testes.
2. Usar destinos de prova para contar chamadas e simular erros. Confirmar que dados protegidos não chegam ao texto, JSON, memória, fila ou diagnóstico de falha. Cobrir liberação em cada retorno antecipado.
3. Rodar a matriz LLVM em Windows e Linux, com e sem GC em `-O0` e `-O2`. Incluir detecção de referências inválidas e descarte de proprietários. Para filas, cobrir produtores simultâneos, saturação, cancelamento, fechamento e falha do consumidor.
4. Comparar o logger atual e o candidato com eventos filtrados, mensagens simples e estruturadas, com e sem timestamp. Separar formatação de I/O usando um destino de contagem, memória e um arquivo pequeno. Medir alocações, bytes, eventos/s, p50, p95, p99, tempo de espera e perdas. Evitar benchmarks longos em disco.
5. Validar a ergonomia com duas aplicações pequenas. Uma CLI precisa separar dados e diagnóstico. Um servidor HTTP precisa correlacionar requisições concorrentes sem registrar conteúdo sensível.

## Referências de projeto

- [Go log/slog](https://pkg.go.dev/log/slog) mostra como compor contexto, atributos e grupos e adiar avaliações caras.
- [OpenTelemetry Logs Data Model](https://opentelemetry.io/docs/specs/otel/logs/data-model/) separa o nome do evento, os tempos, a severidade, o corpo, os atributos e os identificadores de correlação.
- [OpenTelemetry Logs SDK](https://opentelemetry.io/docs/specs/otel/logs/sdk/) distingue processamento, flush e encerramento. A [orientação sobre dados sensíveis](https://opentelemetry.io/docs/security/handling-sensitive-data/) descreve minimização e remoção de atributos.
- O [tracing-appender](https://docs.rs/tracing-appender/latest/tracing_appender/non_blocking/index.html) explicita a escolha entre espera e descarte. Seu [writer rotativo](https://docs.rs/tracing-appender/latest/tracing_appender/rolling/struct.Builder.html) separa rotação de retenção.
- O [logging de alto desempenho do .NET](https://learn.microsoft.com/en-us/dotnet/core/extensions/high-performance-logging) ilustra uma alternativa de geração de código que pode ser reavaliada após medir os custos locais.
