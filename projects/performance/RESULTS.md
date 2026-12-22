# Resultados — 2026-11-25

Foram implementadas e executadas **50 configurações**, em C, Rust e TypedNative
com GC/sem GC onde suportado. Dois perfis separados, com **8.274 amostras de
tempo retidas** no total. Fontes, comandos e limites estão em [README.md](README.md).

## Validação

- **1.099 verificações de borda por perfil** (2.198 no total), O0/O2, incluindo versões instrumentadas.
- **16 rejeições de entrada inválida por perfil** (32 no total).
- Dois aquecimentos e **21 amostras por variante/caso**, em processos novos e ordem intercalada; 4.137 amostras por perfil.
- **591 execuções de contadores por perfil**, separadas dos tempos principais; balanço de alocações/liberações conferido nos ciclos completos sem GC, C e Rust.
- **33 execuções do observador TN**, em cópias isoladas do runtime: domínios, histogramas e durações de coleção reconciliados.
- Controles negativos executáveis rejeitam resultado errado, permutação de campos preservando a soma e overflow de soma/multiplicação C.
- Hashes atuais das fontes e do compilador conferem com os dois manifests; todas as etapas finais terminaram com exit 0.
- Revalidação do ledger existente: OPEN=1 (A41-15), DRIFT=0, REGRESSION=0, ok=206. O caso local não triado descrito abaixo não é coberto por esse ledger.

## Leitura dos resultados

O ECS com reserva e os parsers mostram que TN pode ficar próximo das outras
implementações nesses casos. Isso não se estende aos registros grandes ou às
fábricas de registros contendo arrays fixos. Os números abaixo são destes
programas, com os limites de implementação documentados, e não uma classificação
universal de linguagens.

Os tempos são **milissegundos por workload completo**, não por elemento. Os
parâmetros N/rounds/width estão no JSON. O perfil nativo usa O3 em C/Rust e o
máximo disponível O2 em TN; não deve ser confundido com o perfil O2 genérico.
Não houve builds/testes concorrentes nas rodadas finais de tempo. O ambiente
não tinha TN_GC_THRESHOLD definido. Resultados de rodadas exploratórias foram
excluídos desta síntese.

### Recorte do perfil genérico O2

| Caso | C | Rust | TN GC | TN sem GC |
|---|---:|---:|---:|---:|
| array_sum_slice_10000000 | 8.526 | 8.608 | 11.626 | 11.379 |
| struct_16_direct | 0.055 | 0.127 | 0.127 | 0.126 |
| struct_1024_direct | 0.792 | 5.388 | 55.645 | 54.273 |
| growth_64_exact | 2.517 | 2.143 | 26.071 | 6.775 |
| alloc_small | 1.343 | 1.841 | 5.206 | 2.066 |
| parse_checksum | 3.875 | 3.118 | 3.189 | 3.235 |
| ecs_churn_reserve_1 | 6.846 | 4.610 | 4.908 | 3.321 |
| i4_factory | 0.433 | 0.440 | 1.884 | 0.557 |
| i4_caller_storage | 0.380 | 0.464 | 1.833 | 0.568 |

## O que os testes acrescentam a I3/I4

**I3 não resolve os registros grandes.** Nos casos de cópia/atualização de structs,
os contadores registram zero alocações dentro da medição nas quatro variantes.
O custo inclui atualizar por valor e ler todos os campos para checksum. A diferença
é candidata a investigação de cópias, acessos a campos/arrays, scalar replacement
e lowering dos agregados, não a uma mudança do coletor. CPU nativa melhora TN
nesse grupo, mas a diferença continua; veja as duas tabelas completas.

**I4 agora tem outro alvo mensurado além dos pequenos handles do ECS.** No
crescimento com reserva exata, C/Rust fazem 8 alocações lógicas de buffers;
TN faz **160.008**, inclusive sem GC. São 160 mil construções de registros,
além dos 8 buffers. O IR de `make1`/`make8` contém alocação de temporário de
8/64 bytes: a função retorna um registro contendo um array fixo local.
Isso expõe uma oportunidade de eliminar heap em temporários retornados, mas
não significa que o custo todo seja do allocator de crescimento. Não foi
implementada tal otimização nesta entrega.

**A fábrica proprietária pequena não demonstrou ganho relevante de throughput
sem GC ao usar armazenamento do chamador.** O observador verifica Array<u64>
com 40 bytes e OwnedRecord com 48 bytes. A fábrica contém um `tn_alloc(40, 8)`
no IR: é o handle local Array, não um bloco de 48 bytes do registro externo.
Em 100 ciclos, a fábrica faz 100 blocos de 1 byte (buffers vazios), 100 handles
de 40 bytes e 100 buffers maiores; a forma do chamador evita os 100 handles,
mas mantém os buffers. Isso reduz 300 para 200 alocações TN, sem demonstrar um
ganho expressivo neste workload. Tamanhos e pontos do IR foram conferidos;
o histograma sozinho não identifica tipos de alocação.

**I3 continua condicionado à prova de aliases.** Os ciclos de buffers pequenos
expõem diferença entre GC/sem GC, e o grafo exercita referências gerenciadas e
sobrevivência. A41-15 continua aberto: não foi autorizado free automático por
PointerFree nem alterada a política de classes. O observador mede coleções reais
em cópias instrumentadas, sem confundir sweep GC com contadores de system_free.

### Observador de GC (medianas de três execuções; perturbado)

| Grafo | Coleções | p95 da coleção ms | Total index ms | Total mark ms | Total sweep ms |
|---|---:|---:|---:|---:|---:|
| sobrevivência 0% | 8 | 2.474 | 12.121 | 0.026 | 3.035 |
| sobrevivência 50% | 9 | 2.388 | 13.582 | 1.266 | 2.668 |
| sobrevivência 100% | 9 | 2.458 | 14.078 | 1.448 | 3.295 |

Latência de ciclo e pausa de GC são métricas diferentes. Esses tempos não são
subtraídos dos tempos stock como uma decomposição exata. Histogramas incluem
setup e toda a execução, enquanto os contadores públicos da tabela referem-se
ao intervalo de trabalho.

## Limitação encontrada e preservada

A forma anterior de consulta que devolvia Array<usize> diretamente foi aceita
pelo compilador e encerrou o programa sem GC com erro de heap na borda vazia.
A causa não foi triada; nenhuma correção de compilador é reivindicada. A suíte
final usa um registro proprietário Plan e pares tipados, com crescimento e
reservas iguais nas três linguagens. O repro, hash e configuração estão em
[repros/raw_array_return.json](repros/raw_array_return.json). Não roda na suíte
normal. Esse achado impede afirmar que todo programa equivalente testado na
preparação funcionou; os **50 casos finais** passaram suas verificações.

## Tabelas completas

Amostras brutas, p95, mínimo/máximo, RSS, contadores e saídas ficam nos JSONs.
Os campos de contadores das amostras stock são zero porque a instrumentação
está desabilitada; use `allocation_diagnostics` para as contagens medidas.

### Perfil generic

| Caso | C ms | Rust ms | TN GC ms | TN sem GC ms |
|---|---:|---:|---:|---:|
| array_sum_index_1000 | 0.758 | 0.997 | 1.988 | 1.982 |
| array_sum_slice_1000 | 0.808 | 0.686 | 1.118 | 0.952 |
| array_update_index_1000 | 0.847 | 1.214 | 1.123 | 1.128 |
| array_update_slice_1000 | 0.722 | 0.814 | 1.143 | 1.112 |
| array_filter_1000 | 5.998 | 2.041 | 7.404 | 2.372 |
| array_sum_index_1000000 | 0.802 | 1.082 | 2.084 | 2.095 |
| array_sum_slice_1000000 | 0.726 | 0.752 | 0.986 | 1.026 |
| array_update_index_1000000 | 1.113 | 1.413 | 1.466 | 1.401 |
| array_update_slice_1000000 | 1.128 | 1.342 | 1.544 | 1.623 |
| array_filter_1000000 | 7.199 | 3.558 | 4.763 | 5.388 |
| array_sum_index_10000000 | 8.740 | 11.623 | 21.224 | 21.419 |
| array_sum_slice_10000000 | 8.526 | 8.608 | 11.626 | 11.379 |
| array_update_index_10000000 | 13.065 | 15.739 | 15.896 | 16.546 |
| array_update_slice_10000000 | 12.388 | 13.283 | 16.045 | 16.330 |
| array_filter_10000000 | 71.651 | 34.922 | 40.525 | 44.768 |
| struct_16_direct | 0.055 | 0.127 | 0.127 | 0.126 |
| struct_16_optional | 0.058 | 0.132 | 0.132 | 0.155 |
| struct_16_result | 0.054 | 0.129 | 0.134 | 0.137 |
| struct_64_direct | 0.106 | 0.444 | 0.299 | 0.308 |
| struct_64_optional | 0.105 | 0.436 | 0.290 | 0.286 |
| struct_64_result | 0.109 | 0.442 | 0.325 | 0.283 |
| struct_256_direct | 0.213 | 1.851 | 10.400 | 10.255 |
| struct_256_optional | 0.191 | 2.833 | 11.795 | 11.775 |
| struct_256_result | 0.198 | 2.780 | 12.075 | 11.716 |
| struct_1024_direct | 0.792 | 5.388 | 55.645 | 54.273 |
| struct_1024_optional | 0.740 | 7.758 | 56.861 | 57.725 |
| struct_1024_result | 0.806 | 7.189 | 58.679 | 57.736 |
| growth_8_none | 0.778 | 0.299 | 22.384 | 5.654 |
| growth_8_exact | 0.566 | 0.194 | 18.394 | 4.643 |
| growth_8_small | 0.833 | 0.475 | 19.014 | 5.056 |
| growth_64_none | 5.156 | 3.972 | 30.633 | 10.202 |
| growth_64_exact | 2.517 | 2.143 | 26.071 | 6.775 |
| growth_64_small | 2.879 | 2.255 | 28.271 | 8.523 |
| alloc_small | 1.343 | 1.841 | 5.206 | 2.066 |
| alloc_large | 1.750 | 3.172 | 5.312 | 7.118 |
| parse_checksum | 3.875 | 3.118 | 3.189 | 3.235 |
| parse_records | 5.925 | 3.577 | 3.970 | 3.711 |
| i4_factory | 0.433 | 0.440 | 1.884 | 0.557 |
| i4_caller_storage | 0.380 | 0.464 | 1.833 | 0.568 |
| graph_survive_0 | 3.263 | 3.616 | 21.628 | não suportado |
| graph_survive_50 | 5.726 | 6.063 | 24.143 | não suportado |
| graph_survive_100 | 7.155 | 7.827 | 31.781 | não suportado |
| ecs_insert_reserve_0 | 7.409 | 6.001 | 9.867 | 9.108 |
| ecs_query_reserve_0 | 0.235 | 0.276 | 0.268 | 0.270 |
| ecs_update_reserve_0 | 0.271 | 0.347 | 0.288 | 0.272 |
| ecs_churn_reserve_0 | 8.582 | 6.491 | 12.064 | 10.570 |
| ecs_insert_reserve_1 | 5.831 | 3.954 | 4.168 | 2.702 |
| ecs_query_reserve_1 | 0.245 | 0.279 | 0.262 | 0.271 |
| ecs_update_reserve_1 | 0.271 | 0.283 | 0.276 | 0.278 |
| ecs_churn_reserve_1 | 6.846 | 4.610 | 4.908 | 3.321 |

[JSON completo](target/generic_final/results.json) · [Verificações](target/generic_final/verification.json)

### Perfil native

| Caso | C ms | Rust ms | TN GC ms | TN sem GC ms |
|---|---:|---:|---:|---:|
| array_sum_index_1000 | 0.640 | 1.019 | 1.940 | 1.951 |
| array_sum_slice_1000 | 0.651 | 0.649 | 0.968 | 0.960 |
| array_update_index_1000 | 0.699 | 1.113 | 0.981 | 1.033 |
| array_update_slice_1000 | 0.704 | 0.821 | 1.049 | 0.987 |
| array_filter_1000 | 1.724 | 2.106 | 6.867 | 2.147 |
| array_sum_index_1000000 | 0.727 | 1.107 | 2.009 | 1.947 |
| array_sum_slice_1000000 | 0.721 | 0.760 | 1.006 | 0.955 |
| array_update_index_1000000 | 1.005 | 1.354 | 1.380 | 1.419 |
| array_update_slice_1000000 | 1.057 | 1.076 | 1.357 | 1.402 |
| array_filter_1000000 | 3.138 | 3.889 | 4.795 | 6.012 |
| array_sum_index_10000000 | 7.873 | 10.963 | 19.547 | 19.746 |
| array_sum_slice_10000000 | 8.172 | 8.356 | 11.609 | 11.517 |
| array_update_index_10000000 | 13.018 | 16.247 | 15.852 | 16.356 |
| array_update_slice_10000000 | 13.873 | 14.513 | 16.892 | 16.703 |
| array_filter_10000000 | 29.924 | 39.350 | 41.898 | 47.465 |
| struct_16_direct | 0.054 | 0.077 | 0.128 | 0.128 |
| struct_16_optional | 0.058 | 0.092 | 0.155 | 0.129 |
| struct_16_result | 0.055 | 0.077 | 0.126 | 0.137 |
| struct_64_direct | 0.108 | 1.041 | 0.279 | 0.281 |
| struct_64_optional | 0.114 | 1.435 | 0.282 | 0.285 |
| struct_64_result | 0.111 | 1.448 | 0.286 | 0.282 |
| struct_256_direct | 0.208 | 1.864 | 6.594 | 6.783 |
| struct_256_optional | 0.193 | 3.573 | 6.485 | 6.325 |
| struct_256_result | 0.189 | 3.554 | 6.594 | 6.384 |
| struct_1024_direct | 0.790 | 5.240 | 26.881 | 27.150 |
| struct_1024_optional | 0.775 | 7.543 | 31.930 | 32.202 |
| struct_1024_result | 0.732 | 7.525 | 32.037 | 32.226 |
| growth_8_none | 0.437 | 0.328 | 23.373 | 5.428 |
| growth_8_exact | 0.201 | 0.202 | 18.797 | 4.530 |
| growth_8_small | 0.461 | 0.279 | 21.436 | 5.040 |
| growth_64_none | 4.408 | 3.950 | 32.164 | 10.345 |
| growth_64_exact | 1.869 | 1.831 | 27.619 | 6.950 |
| growth_64_small | 2.290 | 2.141 | 29.256 | 8.371 |
| alloc_small | 1.361 | 1.760 | 5.144 | 2.390 |
| alloc_large | 1.643 | 4.725 | 5.438 | 7.324 |
| parse_checksum | 4.099 | 3.486 | 3.127 | 3.168 |
| parse_records | 4.628 | 3.800 | 4.021 | 3.920 |
| i4_factory | 0.491 | 0.433 | 1.914 | 0.539 |
| i4_caller_storage | 0.454 | 0.471 | 1.789 | 0.541 |
| graph_survive_0 | 2.984 | 3.408 | 23.699 | não suportado |
| graph_survive_50 | 5.560 | 6.021 | 24.574 | não suportado |
| graph_survive_100 | 7.108 | 8.037 | 25.357 | não suportado |
| ecs_insert_reserve_0 | 6.723 | 5.646 | 9.460 | 8.960 |
| ecs_query_reserve_0 | 0.228 | 0.258 | 0.267 | 0.268 |
| ecs_update_reserve_0 | 0.256 | 0.286 | 0.297 | 0.283 |
| ecs_churn_reserve_0 | 7.298 | 5.923 | 10.887 | 10.108 |
| ecs_insert_reserve_1 | 4.723 | 2.163 | 3.494 | 2.494 |
| ecs_query_reserve_1 | 0.236 | 0.265 | 0.262 | 0.257 |
| ecs_update_reserve_1 | 0.261 | 0.293 | 0.324 | 0.282 |
| ecs_churn_reserve_1 | 5.372 | 2.775 | 4.294 | 2.853 |

[JSON completo](target/native_final/results.json) · [Verificações](target/native_final/verification.json)


## Registro de entrega ENG-6.1

```yaml
spec_ref: "Contratos existentes: Phase 18 rev 11, Phase 41 rev 18 e Phase 50 rev 111 (frozen); CONTRACT.md local. Sem mudança normativa."
files_changed:
  - path: "projects/performance/"
    why: "Implementações independentes TN/C/Rust, gerador de larguras concretas, executor/oracle, controles negativos, observador, repro e documentação."
  - path: "AGENTS.md"
    why: "Registrar revalidação do ledger nesta sessão e evidência final."
invariants_preserved:
  - "Nenhuma alteração de compilador/runtime/stdlib nesta etapa; sem alteração de ABI, Drop, classes ou regra de empréstimos."
  - "Mesmos algoritmos, populações, payloads e reservas por workload; representações de handles e allocators continuam próprios das linguagens."
  - "Tempos stock separados de contadores e de instrumentação do coletor."
  - "Sem commit, merge ou edição dos projetos anteriores; projects continua ignorado pelo Git."
spec_gaps_found:
  - description: "Forma aceita de retorno direto de Array no ECS falha com heap error sob no-GC; causa não triada."
    marker: "PERF-RAW-RETURN-1: repros/raw_array_return.tn e .json (registro local, não closure de ledger)"
    resolution_chosen: "Preservar repro/erro, não usá-lo como tempo válido; usar Plan proprietário na suíte final. Não afirmar correção."
tests_added:
  - "50 configurações x dois perfis; 2198 execuções de borda e 32 rejeições de parsing inválido."
  - "Controles de checksum errado, permutação preservando soma e overflow C."
  - "Verificação explícita de E2004 para grafo sob --no-gc."
commands_run:
  - cmd: "python projects/performance/controls.py"
    result: "pass"
    note: "Todos os controles falham pelo motivo esperado; arquivos de produção não são mutados."
  - cmd: "python projects/performance/run.py --repeat 21 --out projects/performance/target/generic_final"
    result: "pass"
    note: "50 casos, 4137 amostras stock, 591 diagnósticos de contadores; exit 0."
  - cmd: "python projects/performance/run.py --profile native --repeat 21 --out projects/performance/target/native_final"
    result: "pass"
    note: "50 casos, 4137 amostras stock, 591 diagnósticos de contadores; exit 0."
  - cmd: "python projects/performance/diagnose.py"
    result: "pass"
    note: "33 observações, histogramas/domínios/coleções reconciliados; layout e ponto de alocação da fábrica verificados; exit 0."
  - cmd: "clang -std=c11 -Wall -Wextra -Werror -D_CRT_SECURE_NO_WARNINGS -fsyntax-only projects/performance/bench.c projects/performance/support.c; rustfmt --check projects/performance/bench.rs; python -m py_compile projects/performance/*.py"
    result: "pass"
    note: "Verificação sintática/estilo; Python validado por arquivos explícitos."
  - cmd: "python scripts/reverify_gaps.py --tn reports/ecs-implementation/tn-final.exe; python scripts/check_status.py; git diff --check"
    result: "pass"
    note: "Ledger: OPEN=1 DRIFT=0 REGRESSION=0 ok=206; status consistente; diff sem erro de whitespace. Gates completos do compilador não repetidos: fontes do compilador/runtime/stdlib não mudaram nesta etapa."
metrics_exceeded:
  - rule_id: "ENG-3.1 / ENG-3.2 / ENG-3.3 / ENG-3.4"
    value: "Dispatchers de catálogo: C work ~123 linhas, Rust work ~257; múltiplos kernels e loops aninhados."
    justification: "Código local de benchmark agrupa IDs de kernels equivalentes para auditoria lado a lado. Dividir em framework/despacho dinâmico acrescentaria abstração e poderia alterar medição; não é código de produção do compilador."
open_risks:
  - "Windows, um mutator, sem validação em Linux/macOS ou concorrência."
  - "Buffer genérico C, monomorfização TN/Rust, metadados e allocators diferentes podem explicar parte das diferenças; sem classificação universal."
  - "Grafo não possui variante no-GC; recuperação GC e explícita são estratégias diferentes."
  - "Registros incluem checksum completo; crescimento inclui fábrica de registros. Não atribuir todo o tempo a uma única operação."
  - "PERF-RAW-RETURN-1 e A41-15 continuam abertos; I3/I4 não foram implementados."
```
