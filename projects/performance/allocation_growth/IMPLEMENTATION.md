# Phase 15 rev 6: resultado medido e próximos passos

Implementação na worktree `codex/borrow-safety-no-gc`, 2026-11-25. Comparação pareada do mesmo código-fonte com os compiladores anterior e atual. Nenhuma alteração no runtime de produção.

## Método

N=20.000 registros, R=8; larguras 8/64 bytes; O2 genérico, sem LTO. 21 amostras por configuração, após duas execuções de aquecimento, ordem intercalada aleatória em processos novos. Tempos do trabalho interno, sem contadores.

1008 amostras de tempo, 216 verificações de conteúdo/checksum nos limites N=0,1,17,20.000, 72 execuções separadas de contadores e 32 verificações da fronteira factory/caller de owners. Todos os estágios concluídos; hashes de fontes, compiladores, runtimes e binários conferidos. A verificação TN percorre todos os campos; neste grupo C/Rust são conferidos pelo checksum calculado por um oráculo independente.

Compilador atual: `af884ef2592c52ceb69dfd9983ba71b4bbeb76f2acd882a239cf061665ff0f61`. Baseline: `6dd53b4e8e879c8f9a7edc6ac435a1f383354faae765a8bda5979104e8deb902`. Dados brutos, dispersão e hashes: `target/implementation/`. Resultados são locais a Windows x64; não constituem um ranking universal das linguagens.

## Mesmo programa: antes/depois e C/Rust

Medianas em ms. C e Rust foram reconstruídos em O2; Rust mantém overflow checks. Containers/allocators e especialização não são idênticos entre linguagens.

| Registro | Reserva | TN GC antes | TN GC atual | TN no-GC antes | TN no-GC atual | C | Rust |
|---|---|---:|---:|---:|---:|---:|---:|
| 8 B | sem reserva | 22.002 | 1.188 | 5.031 | 0.932 | 0.872 | 0.331 |
| 8 B | exata | 16.536 | 0.448 | 4.180 | 0.230 | 0.529 | 0.211 |
| 8 B | insuficiente | 19.263 | 0.831 | 4.737 | 0.663 | 0.844 | 0.273 |
| 64 B | sem reserva | 32.209 | 7.043 | 10.888 | 5.984 | 6.171 | 5.570 |
| 64 B | exata | 25.376 | 2.188 | 6.514 | 2.193 | 2.616 | 1.836 |
| 64 B | insuficiente | 27.528 | 3.608 | 8.711 | 3.967 | 3.336 | 2.722 |

## Crescimento de alocações

| Reserva | Antes, GC/no-GC | Atual, GC/no-GC |
|---|---:|---:|
| sem reserva | 160120 | 120 |
| exata | 160008 | 8 |
| insuficiente | 160032 | 32 |

O retorno nomeado passa de R×(N+B) a R×B chamadas lógicas de alocação: o buffer continua crescendo, mas o temporário por registro desaparece. Com reserva exata, 160.008 → 8. Isso não torna o preenchimento constante: ele continua O(N). Nos contadores de no-GC, alocações e liberações se equilibram em todas as execuções; não se infere vazamento a partir de um domínio isolado do runtime.

## Remap nativo: experimento isolado

Mesmo IR do TN atual, relink com runtime original versus uma cópia modificada. O protótipo usa realloc nativo para alinhamentos até a largura do ponteiro; alinhamentos maiores preservam allocate/copy/free. Os tempos abaixo usam runtimes sem observer. A observação in-place ocorre depois, em um binário separado, e não explica individualmente cada amostra de tempo.

| Registro | Reserva | Stock relink ms | Native remap ms | Variação da mediana | Chamadas / in-place / fallback observados |
|---|---|---:|---:|---:|---|
| 8 B | sem reserva | 0.956 | 0.497 | -48.0% | 104 / 76 / 0 |
| 8 B | exata | 0.229 | 0.226 | -1.1% | 0 / 0 / 0 |
| 8 B | insuficiente | 0.622 | 0.572 | -8.0% | 24 / 14 / 0 |
| 64 B | sem reserva | 5.942 | 5.365 | -9.7% | 104 / 68 / 0 |
| 64 B | exata | 2.389 | 2.220 | -7.1% | 0 / 0 / 0 |
| 64 B | insuficiente | 4.017 | 2.744 | -31.7% | 24 / 7 / 0 |

O controle sem crescimento (reserva exata) executou zero chamadas de remap. Mesmo assim, a mediana de 64 B variou -7,1%: essa diferença não pode ser atribuída ao remap e evidencia ruído/layout entre processos. A diferença de -9,7% sem reserva em 64 B é um sinal fraco nesta rodada; os sinais mais fortes foram -48,0% em 8 B sem reserva e -31,7% em 64 B com reserva insuficiente. Consulte min/max/p95 nos dados antes de generalizar. A chamada pode mover o bloco mesmo usando realloc nativo. Nenhuma garantia de crescimento in-place foi adicionada à linguagem.

Os testes isolados cobrem crescer, encolher, tamanho zero, alinhamentos 1/2/4/8/16/64/256, falha injetada e overflow, preservando o bloco anterior em falha. Corromper os bytes preservados faz o controle negativo falhar. O runtime original foi extraído do build atual e conferido com a baseline antes da mutação.

Não foram implementados resize in-place, remap de páginas do SO, realloc gerenciado pelo GC, nem mudança do allocator de produção. O experimento é de SystemAllocator/no-GC, em um mutator, não um teste de concorrência do GC.

## Owners/I4 e I3

A comparação factory/caller de owners mantém os mesmos checksums, alocações e liberações antes/depois em GC e no-GC, para N=0,1,17,4096. Com N=4096 e três rodadas, a fábrica continua em 9 alocações e o preenchimento pelo chamador em 6; no-GC libera respectivamente 9 e 6. Portanto, o temporário de owner continua sendo uma oportunidade separada: esta otimização Copy não implementa return slots para owners. O projeto separado está em `docs/design/owned-return-slots-research.md`: medir primeiro um owner local na stack, depois avaliar construção no destino, preservando Drop, inicialização parcial, loans, pinning, roots e ABI.

I3 continua condicionado à prova de exclusividade/aliases, incluindo A41-15, e ao protocolo de tracing/STW necessário. Ele não resolve a criação dos temporários. Remover alocações na origem e reservar capacidade continuam sendo as primeiras medidas.

Reprodução: `python projects/performance/allocation_growth/native_remap_probe.py`, depois `python projects/performance/allocation_growth/implementation_report.py`. O script requer os compiladores preservados e o build atual em `target/final-gates`. Não há commit ou merge.
