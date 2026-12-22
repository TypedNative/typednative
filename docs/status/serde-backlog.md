# Serde derive de JSON e TOML — backlog

Referência de 2026-12-17. A [API e as convenções de representação](../../manual/09-stdlib.md) estão no manual. A lista cobre trabalho futuro além do primeiro ciclo de correção e ergonomia. Não bloqueia a retomada de outras áreas da stdlib.

## Base entregue

- Conversões explícitas e derivadas, structs e enums genéricos, parâmetros constantes, coleções compostas, arrays fixos com elementos proprietários e comprimento zero.
- Diagnóstico detalhado, inteiros de 64 bits, tamanhos de ponteiro, floats, `rename`, `rename_all`, `alias`, `default`, `skip`, `deny_unknown_fields`, `encode`, `decode` e `decode_slice`.
- [Políticas por direção](../../crates/driver/tests/serde_directions.tn) com `ToJson`, `FromJson`, `ToToml`, `FromToml`, limites genéricos por uso, `skip_serializing`, `skip_deserializing` e `skip_serializing_if`. A direção complementar pode ser implementada manualmente no mesmo tipo.
- Casos de referência em [typed_serde.rs](../../crates/driver/tests/typed_serde.rs), [composed_serde_cases.tn](../../crates/driver/tests/composed_serde_cases.tn) e [serde_options.tn](../../crates/driver/tests/serde_options.tn).

- [Datas em JSON e TOML](../../manual/09-stdlib.md#dates-in-json-and-toml) usam as mesmas conversões explícitas e derivadas. `Date` e `DateTime` são locais, `OffsetDateTime` mantém o offset em minutos e `Timestamp` representa o instante em UTC. A fração conserva os nanossegundos.

### Composição de campos com `flatten`

Os [casos de expansão](../../crates/driver/tests/serde_flatten_more.tn) incluem parâmetros de tipo e comprimento, structs exportadas importadas por nome e por módulo, grupos opcionais e mapas de chaves textuais. A descoberta refaz a expansão dependente de imports mesmo quando o arquivo consumidor está em cache. Uma chave ou alias ativa o grupo opcional. O mapa recebe as chaves restantes e valida seus valores inclusive em modo estrito.

O [teste de mapas opcionais e reexportações](../../crates/driver/tests/serde_flatten_complete.tn) cobre grupos com mapas opcionais, cadeias de reexportações públicas e colisões dinâmicas em campos, variantes e coleções. Sem chaves extras, o mapa opcional vira `none`. Uma chave extra ativa os grupos opcionais que contêm o mapa. O `encode` valida os valores emitidos e preserva a conversão direta por `to_value`.

O [teste de composição](../../crates/driver/tests/serde_flatten.tn) cobre expansão aninhada de structs obrigatórias derivadas no mesmo arquivo, aliases, colisões, defaults, descarte parcial, direções independentes e conversões manuais complementares. O compilador verifica nomes de entrada e saída separadamente.

**Decisão de semântica.** A política de campos desconhecidos de uma struct expandida não estava especificada. Como as chaves compartilham um objeto ou tabela, basta uma declaração participante exigir `deny_unknown_fields` para validar a união dos campos legíveis e aliases. Um objeto aninhado sem `flatten` continua independente. O caminho do erro usa a chave do documento.

## P0 — critérios de regressão

**Integrado em 17/12/2026 no commit `7a174dee`.** Toda struct derivada valida o tipo do valor antes de decidir se os grupos opcionais estão presentes. A [regressão](../../crates/driver/tests/serde_flatten_complete.tn) inclui erros em cinco entradas inválidas em JSON e TOML e controles de presença e descarte.

Reabrir como P0 qualquer caso reproduzível de perda silenciosa de dados fora das convenções documentadas, layout divergente, acesso inválido, vazamento ou descarte duplo. Conservar a cobertura de erros parciais e de colisões de aliases. Testar as conversões manuais junto com as derivadas.

## P1 — compatibilidade e ergonomia

A revisão de 17/12/2026 mantém as conversões explícitas e os derives por direção. Os testes de integração cobrem três grupos de opções.

- [Defaults e conversores](../../crates/driver/tests/serde_hooks.tn) cobrem fábricas chamadas apenas na ausência da chave, coleções vazias, campos opcionais, políticas por direção e funções específicas de JSON e TOML.
- [Representações de enums](../../crates/driver/tests/serde_representations.tn) incluem tag interna configurável, externa, adjacente e ausência de tag. O formato anterior segue como padrão. A leitura sem tag exige uma única correspondência e descarta os candidatos em caso de ambiguidade.
- [Diagnóstico e precisão](../../crates/driver/tests/serde_precision.tn) cobrem caminhos com segmentos literais, rejeição opcional de valores não finitos em JSON e arredondamento de inteiros nos limites de precisão de `f32` e `f64`.

### Entregas da revisão 130

- Os campos nomeados de variantes compartilham renomeação, aliases, defaults, hooks e filtros por direção das structs. A validação reserva a tag e rejeita nomes ambíguos.
- Os erros detalhados preservam o caminho textual e oferecem segmentos tipados e comprimentos em divergências de arrays fixos.
- Linux x86-64 com glibc 2.39 passou em 92 execuções de 23 programas. A matriz inclui os cinco testes diretos de JSON e TOML. A projeção por tokens foi repetida em separado depois da inclusão do teste.

### Outras melhorias de compatibilidade

- Revisão 134. A API curta agora preserva a chave desconhecida em `UnknownField`. Os [testes](../../crates/driver/tests/serde_precision.tn) descartam o documento antes de ler o erro. A revisão 136 associa erros de conversão ao valor textual quando a localização está disponível.
- Os [opcionais aninhados](../../crates/driver/tests/serde_nested.tn) preservam os três estados do campo nos dois formatos. Camadas ambíguas em JSON exigem conversores explícitos.

### Matrizes genéricas e erros de conversores

O [parser](../../crates/parser/src/pat_ty.rs) tratava um parâmetro de
`Matrix<T, N>` como uma dimensão nativa. Isso causava E5407 ao repassar
`N` e E2407 no `implements` gerado pelo derive. `Matrix`, `Mat`, `Vec` e
`Simd` definidos pelo usuário agora seguem a resolução de parâmetros
genéricos. As regras de `mat`, `vec`, `simd` e `AlignedPtr` continuam
as mesmas.

A [regressão de JSON e TOML](../../crates/driver/tests/serde_matrix.tn)
combina uma matriz quadrada de strings com dois grupos `flatten`. Testa
leitura por alias, escrita pelo nome canônico e conversões explícitas de
matrizes de inteiros. Os conversores manuais recebem o valor uma única vez.
Uma chave duplicada ou uma linha de tamanho incorreto antes do campo
impede a chamada. Para falhas dentro do conversor, o teste verifica
caminhos como `["v1.id"].v`, posição do valor inválido e ausência de
posição para campo ausente. A chave desconhecida continua legível após
o descarte da árvore de entrada. As execuções sem GC conferem o balanço
de alocações e liberações, inclusive em falhas parciais.

Na cópia de teste da base `b92b4c65` com a correção, passaram no Windows
os 97 testes do parser, os 21 de `typed_serde`, os quatro de `json`, o
de `toml` e dez casos de argumentos constantes e dimensões nativas.
No QEMU x86-64 com glibc 2.39 passaram as 16 execuções de `serde_matrix`,
`serde_hooks`, `serde_flatten` e `serde_precision`, com e sem GC em
`-O0` e `-O2`.

## P2 — desempenho e arquitetura

- Medir o custo do DOM, da busca de campos e da validação estrita. Comparar por tamanho, número de aliases e posição do erro. Registrar tempo, memória e alocações com a mesma entrada.
- Gerar despacho de campos em passagem única com comparação final das chaves, preservando duplicatas e aliases. Avaliar o reaproveitamento de `plan_fields`.
- Ler JSON com o leitor de tokens e escrever diretamente em buffers reutilizáveis. Avaliar streaming, views emprestadas, arena e construção direta de arrays fixos com descarte do prefixo. Medir TOML separadamente.
- Avaliar geração por AST em vez de reanálise de código textual. Compartilhar regras de campos entre formatos antes de considerar outros codecs.

## Matriz Linux de serialização tipada

O [workflow](../../.github/workflows/serde-linux.yml) roda sob demanda e em pull requests que alteram os arquivos monitorados. O [preparador](../../scripts/test_serde_linux.py) compila os 20 programas de [serialização tipada e ABI](../../crates/driver/tests/typed_serde.rs) e cinco testes diretos de JSON e TOML. O [executor](../../scripts/serde_linux/run.sh) usa `TN_GC_THRESHOLD=1`, exige saída de erro vazia e limita cada execução a 120 segundos. Quatorze programas precisam emitir exatamente `balanced` sem GC. Os demais casos exigem saída vazia.

- [Precisão](../../crates/driver/tests/serde_precision.tn) cobre os limites de arredondamento de `f32` e `f64`, valores não finitos e caminhos com caracteres especiais.
- [Derives por direção](../../crates/driver/tests/serde_directions.tn) incluem conversões manuais complementares. Um teste de compilação separado rejeita interfaces ausentes e predicados de omissão que escrevem ou consomem o valor.
- Os três programas de `flatten` exercitam aliases, colisões, campos desconhecidos, opcionais e mapas. O caso de [reexportações](../../crates/driver/tests/serde_flatten_complete.tn) importa `bridge`, que reexporta `facade`, que por sua vez reexporta `flatten_model`.
- [Arrays proprietários](../../crates/driver/tests/owned_fixed_serde.tn) e [valores compostos](../../crates/driver/tests/composed_serde_cases.tn) verificam quais elementos já inicializados são descartados quando a conversão falha e em que ordem. Essas asserções valem também com GC.

Para reproduzir em Linux com Python 3.10 ou posterior, Clang e o toolchain Rust do projeto, use um diretório de saída novo.

```sh
set -eu
cargo build --locked -p driver --bin tn
cargo test --locked -p driver --test typed_serde one_way_derive_rejects_missing_interfaces_and_unsafe_predicates -- --exact
python3 scripts/test_serde_linux.py --out target/serde-linux
sh target/serde-linux/run.sh
```

Para compilação cruzada em um ambiente já configurado com Clang e sysroot Linux, acrescente `--target-triple x86_64-unknown-linux-gnu` ao preparador. Execute `python3 scripts/qemu_linux.py target/serde-linux` com a imagem-base local preparada. Os filtros `--opt O0` e `--opt O2` reutilizam os binários.

### Rodada local de 18/12/2026

Com a base `734f3d4f` e a matriz ampliada, foram 72 execuções aprovadas no QEMU com Ubuntu 24.04.5 x86-64 e glibc 2.39. A compilação cruzada ocorreu no Windows. Os dois perfis de otimização reutilizaram a imagem-base.

| Modo | Com GC | Sem GC | Marcadores de balanço sem GC |
| --- | ---: | ---: | ---: |
| `-O0` | 18/18 | 18/18 | 12/12 |
| `-O2` | 18/18 | 18/18 | 12/12 |

O compilador no host rejeitou os três programas inválidos com os diagnósticos esperados. Na VM, quatro controles negativos confirmaram que o executor detecta marcador ausente, programa extra sem verificação, status de falha e saída inesperada. O GitHub Actions hospedado não foi executado nesta rodada.

## Validação de cada incremento

Executar `cargo test -p driver --test typed_serde --test json --test toml`. Os testes LLVM exercitam GC e `--no-gc` em `-O0` e `-O2`. Validar também o parser para atributos inválidos. Conservar o controle de ABI do backend C onde houver suporte. Novas otimizações devem demonstrar ganho sem alterar as conversões explícitas ou a representação padrão.
