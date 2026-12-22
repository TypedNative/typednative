# Ergonomia das APIs públicas da biblioteca TypedNative

**Escopo.** Revisão estática da árvore de trabalho sobre `542b2f60`, incluindo alterações locais. O [registro de módulos](../../crates/resolve/src/stdlib.rs) contém 63 caminhos de importação, 20 de `core`, 10 de `alloc` e 33 de `std`. São 62 superfícies distintas porque `std.http` e `std.net.http` compartilham a implementação. A revisão cobre as famílias públicas, inclusive as operações fornecidas pelo compilador que aparecem pelo prelude. Não inclui APIs Rust internas, ABI do runtime ou CLI do compilador.

**Método.** Cruzei o registro `source`, declarações embutidas e em arquivos `.tn`, [geração matemática](../../crates/resolve/src/stdlib/math.rs), [manual](../../manual/09-stdlib.md) e [usos nos testes](../../crates/driver/tests). Procurei escolhas escondidas em argumentos, mudanças de operação ao configurar uma opção, unidades ambíguas, perda de valores em erros e diferenças entre chamadas síncronas e assíncronas. A análise é por fluxo de uso. Não certifica individualmente cada sobrecarga em execução.

A [diretriz para novas APIs](../../AGENTS.md#public-api-ergonomics) orienta revisões. O levantamento inicial está preservado abaixo para comparação.

## Implementação da revisão

| Prioridade | Resultado | Verificação |
| --- | --- | --- |
| P0 · canais | O manual começa com envio recuperável, propriedade do valor recusado e drenagem. Os métodos estritos continuam disponíveis. | [Recuperação e descarte](../../crates/driver/tests/channel_recovery.tn) e [fechamento com espera registrada](../../crates/runtime-c/tests/channel.rs). |
| P1 · tempo | `from_secs` e `from_millis` saturam. `try_from_secs` e `try_from_millis` devolvem `none` no excesso. | [Limites e deadline](../../crates/driver/tests/duration_units.tn). |
| P1 · TLS | `ClientTls.configure` recebe confiança e relógio explícitos. `client_identity` e `session_resumption` configuram o mesmo valor. | [HTTPS síncrono e assíncrono](../../crates/driver/tests/tls_fixtures/http_https.tn), casos 26 a 28. |
| P1 · CSV | `decoder<T>` aceita as duas configurações por `DecoderOptions`. `limited_decoder<T>` continua funcionando. | [Leitura incremental](../../crates/driver/tests/csv_typed.tn), inclusive limite exato e excesso entre blocos. |
| P1 · CLI e FS | `flag` e `option` aceitam um ou dois nomes. `WatchOptions.default()` observa filhos diretos e `scope(.Recursive)` inclui subpastas. | [Opções e validação](../../crates/driver/tests/cli_watch_options.tn) e [observação do sistema de arquivos](../../crates/driver/tests/os_watch.rs). |
| P2 · descoberta e consistência | O [manual](../../manual/09-stdlib.md) apresenta os fluxos principais e explica as variantes por empréstimo, custo e execução. O autocomplete prioriza o cliente gerenciado, os fluxos padrão e o decoder comum. | [Importações, sugestões e sobrecargas](../../crates/analysis/tests/completion.rs). |
| P2 · diagnósticos | Os imports da biblioteca que sombreavam o tipo `string` agora usam alias. | [Compilação dos exemplos e verificação de W4302](../../crates/driver/tests/stdlib_examples.rs). |

As alterações de contrato estão nas fases [50](../plans/phase-50-core-standard-library.md) e [51](../plans/phase-51-os-filesystem-process-library.md). As contagens e os exemplos de atrito abaixo descrevem a situação anterior à implementação.

## Diagnóstico original e critérios de aceitação

| Prioridade | Evidência no uso atual | Mudança proposta e critério de aceitação |
| --- | --- | --- |
| P0 · encerramento | O primeiro exemplo de `Channel` no manual usa `send` e `receive`. Funciona na ordem mostrada. Com fechamento concorrente, enviar após fechar ou receber após esvaziar um canal fechado aborta. | Abrir a documentação com `send_or_closed` e `receive_or_closed`. Mostrar recuperação de `T` via `SendError.into_value()` e drenagem até `none`. Conservar as operações estritas e explicar a precondição antes de usá-las. Verificar fechamento antes do envio, durante espera e após o último item, com descarte único. |
| P1 · tempo | `Duration(5000000000)` significa 5 segundos. Há 138 ocorrências de `Duration` com literal de pelo menos seis dígitos em 13 arquivos de testes do driver. O tipo oferece `as_millis` e `as_secs` na saída. | Primeiro incremento de código recomendado. Adicionar construção em milissegundos e segundos com política explícita de overflow. Manter o construtor em nanossegundos. Testar zero, limite, excesso, equivalência e uso com `Deadline.after`. |
| P1 · TLS | O exemplo principal de HTTPS usa `ClientTls.new(move roots, tls.VerificationTime.system_clock(), none, true)`. O último par significa ausência de identidade do cliente e retomada ativada. | Permitir configurar identidade e retomada pelo nome, mantendo confiança e política de tempo explícitas. Validar cliente comum, mTLS e retomada desativada no sync e no async. |
| P1 · CSV | `max_record_bytes` troca `Options` por `LimitedOptions`. A operação tipada muda de `decoder<T>` para `limited_decoder<T>` apesar de ambas devolverem `Result<Decoder<T>, ReadError>`. | Aceitar ambas as configurações pela mesma entrada tipada, preservando `limited_decoder`. Verificar inferência, leitura por blocos, limite exato e excesso. |
| P1 · CLI e arquivos | `Parser.flag(long, short)` e `option` exigem `""` para omitir o nome curto. `WatchOptions(true)` exige saber que o booleano indica recursão. | Permitir declarar a opção só pelo nome longo. Tornar o escopo da observação legível na chamada e documentar o padrão. Preservar validação de nomes e o comportamento atual. |
| P2 · descoberta | `Client.new` e `Client.builder(...).build()` produzem tipos diferentes. `std.io` é reservado enquanto os fluxos padrão ficam em `std.stdio`. | Orientar pela tarefa no manual e no autocomplete. Mostrar cliente gerenciado, fluxos padrão e importações necessárias antes das primitivas especializadas. |
| P2 · diagnósticos | Ao verificar o exemplo de fila com `tn check`, `std.io` e `alloc.io` emitiram W4302 por importar `alloc.string` com o nome do tipo embutido `string`. | Usar alias explícito nos imports conflitantes e verificar um programa consumidor mínimo antes e depois. |
| P2 · consistência | Há famílias com `_slice`, `_view`, `_owned`, `_into`, `_async_cancellable` e combinações. Algumas diferenças expressam custos ou contratos importantes. | Mapear cada variante ao contrato no exemplo da família. Unificar por sobrecarga só quando empréstimo, alocação, erro e inferência continuarem inequívocos. |

P0 indica risco de encerrar um programa durante uma condição operacional comum. A ação imediata é orientar o uso seguro dos métodos disponíveis. P1 reduz erros ou mudanças desnecessárias no código chamador. P2 melhora descoberta sem exigir migração.

Para reproduzir a contagem de durações, procurar `\bDuration\(\d[\d_]{5,}\)` nos arquivos `crates/driver/tests/*.tn` diretamente nesse diretório. A contagem mede repetição textual, incluindo cenários de teste, e não defeitos. Os exemplos estão em [HTTP](../../crates/driver/tests/http_builder_cases.tn), pipelines e [log](../../crates/driver/tests/log_p1.tn).

## Como revisar uma chamada

Os trechos usam APIs existentes e pressupõem os tipos e imports dos testes vinculados. Cada bloco mostra um cenário independente.

### Um padrão que vale repetir

Em [log](../../crates/driver/tests/log_p1.tn) o nome da opção e a unidade do limite ficam visíveis. A operação final continua sendo `build()`. Para revisar uma proposta, escreva os três usos abaixo antes de escolher a assinatura.

```tn
import std.log as log;

function example(): i32 {
    let defaults = try log.queue().build() else { return 1; };
    let smaller = try log.queue().max_records(128).build() else { return 2; };
    match (log.queue().max_records(0).build()) {
        Err(e) => {
            match (e) {
                .InvalidCapacity => { return 0; },
                _ => { return 3; },
            }
        },
        Ok(_) => { return 4; },
    }
}
```

Exemplo ilustrativo. O [construtor da fila](../../crates/resolve/src/std_log_queue.tn) rejeita capacidade zero antes de alocar recursos. A política de sobrecarga também pode ser lida diretamente em `.overflow(.Wait)` ou `.overflow(.Discard)`. Para converter uma data ou pesquisar uma substring, uma função direta continua mais simples.

### Quando uma opção muda a chamada inteira

Compare os usos de [CSV tipado](../../crates/driver/tests/csv_typed.tn) e as [assinaturas](../../crates/resolve/src/std_csv.tn).

```tn
let write reader = try csv.decoder<User>(csv.options()) else { return false; };
```

```tn
let cfg = csv.options().delimiter(';').max_record_bytes(16);
let write reader = try csv.limited_decoder<User>(cfg) else { return 1; };
```

O delimitador mantém `Options`. É o limite que obriga o chamador a conhecer um segundo nome. Já `csv.options().reader()` e `csv.options().max_record_bytes(16).reader()` mantêm o verbo e permitem que a inferência escolha o leitor. Esse é o comportamento desejável no caminho tipado.

### Quando manter os nomes separados

Em [Channel](../../crates/driver/tests/channel_recovery.tn), `try_send` tenta enviar sem esperar. `send_or_closed` pode bloquear e devolve o valor no erro. `send_cancellable` acrescenta token e deadline. Trocar uma pela outra muda a garantia de progresso. Um exemplo de produtor deve indicar quem fica com o valor se o receptor fechar o canal. Um consumidor que precisa distinguir fila temporariamente vazia de fim do fluxo pode aguardar com `receive_or_closed`. Consulte também os [testes de espera](../../crates/driver/tests/channel_wait.tn).

## Cobertura por família

Cada caminho do registro aparece uma vez nas tabelas. A coluna da direita indica o que preservar ou conferir em futuras mudanças. Os pontos de entrada de `core` e `alloc` ficam principalmente em [stdlib.rs](../../crates/resolve/src/stdlib.rs). A [Fase 50, seção 2.5](../plans/phase-50-core-standard-library.md) define a disponibilidade pelo prelude.

### Primitivas e protocolos

| Importações | Leitura pelo chamador | Orientação |
| --- | --- | --- |
| `core.cmp`, `core.hash`, `core.ops` | Igualdade, ordenação, hash e descarte aparecem em operações genéricas. | Mostrar o uso em uma coleção antes do protocolo. Preservar a coerência entre igualdade e hash. |
| `core.numeric`, `core.default`, `core.parse`, `core.result` | A inferência reduz anotações quando o tipo destino é conhecido. Ausência, falha e valor padrão têm significados distintos. | Mostrar `try` e recuperação com erro tipado. Evitar converter entrada inválida em valor padrão silenciosamente. |
| `core.iter`, `core.iter_adapters`, `core.range`, `core.slice` | `next`, `map`, `filter` e `fold` compõem operações. Os adaptadores têm importação própria. | Incluir o import no primeiro exemplo encadeado, os limites do intervalo e a origem da memória emprestada. |
| `core.mem`, `core.ptr`, `core.metadata` | Troca e substituição convivem com ponteiros e propriedades de layout. | Manter os detalhes de alinhamento, validade e movimentação na camada especializada. Evitar exigi-los para editar uma coleção. |
| `core.atomic`, `core.task`, `core.cancellation` | Operações atômicas, `Task` e `CancelToken` têm responsabilidades distintas. | Tornar observável onde uma tarefa pode suspender, quem sinaliza e como o erro de cancelamento chega ao chamador. |
| `core.io`, `core.encoding` | `read_exact`, `write_all` e `decode_into` indicam completude ou destino. Em `sniff_bom(bytes, final)` o último argumento depende do estado do fluxo. | Manter o controle explícito no nível de blocos. No leitor comum, expressar fim da entrada por uma operação de conclusão. |
| `core.testing` | Asserções e `expect_abort` distinguem falhas de contrato. | Reservar abort para precondições documentadas. Testar erros recuperáveis pelo valor devolvido. |

### Alocação, coleções e texto proprietário

| Importações | Leitura pelo chamador | Orientação |
| --- | --- | --- |
| `alloc.allocator`, `alloc.scratch` | Escolha do alocador e `reset` controlam custo e validade. | Mostrar a fronteira do empréstimo e a condição para reutilizar a arena. |
| `alloc.unique`, `alloc.rc`, `alloc.arc` | `new`, `try_new` e variantes com alocador formam famílias previsíveis. | Preservar essa simetria. Explicar a diferença entre clonar uma referência e copiar o conteúdo. |
| `alloc.array`, `alloc.collections` | `Array.remove` e `swap_remove` distinguem preservação de ordem. `Map`, `Set` e `Deque` oferecem iteradores próprios. | Documentar custo, valor removido e invalidação. Diferenciar índice de inserção de uma busca bem-sucedida. |
| `alloc.string`, `alloc.io` | `String.as_slice()` empresta. `IoByteBuffer` separa armazenamento reservado de bytes válidos. | Apresentar leitura e escrita seguras primeiro. Mostrar quando copiar para reter os dados após a próxima mutação. |
| `alloc.encoding` | Conversão integral e incremental coexistem com escolhas de BOM, ordem de bytes e substituição. | Destacar a variante estrita e como observar substituições. Evitar multiplicar nomes para cada nova combinação. |

### Texto, tempo, matemática e dados

| Importações | Leitura pelo chamador | Orientação |
| --- | --- | --- |
| `std.text`, `std.regex` | `index_of("ação!", "!")` retorna o byte 6. Contar grafemas é outra operação. Regex compilada pode ser reutilizada com `find_all` ou `for_each_match`. | Incluir UTF-8 multibyte nos exemplos e explicitar a unidade de cada posição. Indicar quando se materializam todos os resultados. Ver [texto](../../crates/resolve/src/std_text_operations.tn) e [regex](../../crates/resolve/src/std_regex.tn). |
| `std.locale`, `std.date` | `locale.format(.PtBR)` é reutilizável e a escolha é um enum. `utc_offset` recebe horas, `utc_offset_minutes` recebe minutos e `offset_date_time` também usa minutos. | Manter a escolha regional por enum. Exemplificar um fuso de meia hora e distinguir [offset fixo e zona](../../crates/resolve/src/std_date.tn). |
| `std.time` | `Duration`, `Instant` e `Deadline` separam intervalo e relógio monotônico. | Tornar a unidade visível na criação da duração. Documentar timeout relativo e prazo absoluto sem reiniciar o orçamento em cada etapa. |
| `std.math` | `tolerance().absolute(...).relative(...)` dá nome a limites. Vetores e coordenadas têm ordem convencional. [Câmera](../../crates/resolve/src/std_math_camera.tn) concentra convenções de projeção. | Preservar chamadas posicionais matemáticas reconhecíveis. Declarar unidade angular, ordem de composição e convenção gráfica nos exemplos. |
| `std.rand` | [`seeded`, `from_system` e `system_u64`](../../crates/resolve/src/std_rand.tn) distinguem repetibilidade, semente do sistema e leitura direta. | Explicar o intervalo de `range`, o caso vazio e a falha do sistema no ponto da escolha. |
| `std.json`, `std.toml` | `encode/decode` operam sobre texto e `to_value/from_value` sobre valores. Há conversões explícitas e [derives por direção](../../crates/driver/tests/serde_directions.tn). JSON também oferece `parse_document`. | Mostrar primeiro o fluxo tipado comum. Reservar a escolha de representação e lifetime para quem precisa navegar ou controlar memória. Preservar erros de sintaxe e de campo. |
| `std.yaml`, `std.csv` | `parse`, `parse_slice` e `parse_bytes` facilitam transferência entre formatos. [YAML](../../crates/resolve/src/std_yaml.tn) devolve `Result` em `stringify`. CSV devolve `String`. | Documentar a diferença de falibilidade. Expor leitura incremental com `feed` e `finish` junto da validação de colunas e do limite por registro. |

### Sistema, concorrência e rede

| Importações | Leitura pelo chamador | Orientação |
| --- | --- | --- |
| `std.context`, `std.testing` | `ProcessContext` fornece capacidades e `TestEnv` separa raízes de teste. | Receber a autoridade mínima na biblioteca. Deixar a montagem do contexto na entrada do programa. |
| `std.io`, `std.stdio` | Acesso a stdin, stdout e stderr está em `std.stdio`. | Apontar do módulo reservado para os fluxos disponíveis e para os protocolos de `core.io`. |
| `std.fs`, `std.path`, `std.os.unix` | `Dir.open` aceita caminhos por `AsPath`. `WalkOptions.default()` dá uma entrada simples. `WatchOptions` exige escolher recursão. | Seguir o [desenho de FS](../design/fs-api-ergonomics-design.md). Explicitar permissões específicas da plataforma, conversão de caminhos com perda e recuperação após overflow do observador. |
| `std.env`, `std.cli` | `var_as`, `arg_as` e `value_as` centralizam conversão. A declaração de opções exige o apelido curto ou uma string vazia. | Manter distintas ausência e falha de conversão. Evitar exigir um marcador para omitir o apelido. |
| `std.process` | `Command.builder` e `Pipeline` nomeiam argumentos e limites. `output_cancellable` recebe dois limites adjacentes. | Priorizar o builder e mostrar quem fecha os pipes e aguarda o filho em falha, timeout e cancelamento. |
| `std.dynlib` | `load<Api>` evita que o consumidor comum faça a resolução de cada símbolo. | Mostrar compatibilidade de família e versão, erro de carga e residência da biblioteca no processo. |
| `std.sync`, `std.parallel`, `std.thread` | `Channel` tem caminhos estritos e recuperáveis. [`ConcurrentMap.get` e `inspect`](../../crates/resolve/src/std_concurrent_map.tn) diferenciam cópia e acesso sob lock. `JoinHandle` isolado não constitui uma API completa de criação de threads. | Explicitar duração do lock, restrições do callback, falhas paralelas e fechamento. Evitar prometer criação de threads pelo nome do módulo. |
| `std.net`, `std.net.tls` | `connect_host_happy_async_cancellable` combina estratégia, execução e cancelamento. [`TlsClientConfig.new_with_options`](../../crates/resolve/src/std_net_tls.tn) recebe seis argumentos. | Agrupar políticas reutilizáveis. Preservar destino, identidade, confiança, prazo e cancelamento por operação segundo o contrato. |
| `std.net.http`, `std.http`, `std.net.http.tls` | [`request_upload_expect`](../../crates/resolve/src/std_http.tn) recebe 10 argumentos e [`request_with_options`](../../crates/resolve/src/std_http_tls.tn) recebe 12. O cliente gerenciado já concentra configuração. `Http2Server` oferece `serve` e `serve_once` nos dois modos. | Apresentar `std.net.http` como entrada principal. Mostrar o import de `ClientSecurity` para `.tls(...)`, responsabilidade pelo corpo e encerramento de WebSocket. Preservar acesso aos protocolos de baixo nível. |

### Observabilidade

| Importações | Leitura pelo chamador | Orientação |
| --- | --- | --- |
| `std.log`, `std.tracing` | `log.queue` nomeia limites e política. `lazy` adia construção, `emit_into` reutiliza buffer. [Spans](../../crates/resolve/src/std_tracing.tn) aceitam contexto explícito. | Mostrar um registro e um span filho antes de filas e rotação. Indicar quem finaliza o span, drena a fila e trata descarte. |
| `std.metrics` | [`Counter.add`](../../crates/resolve/src/std_metrics.tn) satura. `Gauge.add` e `Histogram.observe` podem devolver `false`. Os limites padrão do histograma foram escolhidos para latências em segundos. | Exibir a unidade da amostra e verificar retorno como nos [testes](../../crates/driver/tests/metrics.tn). Documentar sincronização externa ao compartilhar instrumentos. |
