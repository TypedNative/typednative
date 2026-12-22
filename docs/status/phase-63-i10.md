# Fase 63 I10 — Resultados experimentais

[Reprodução](../../scripts/phase63/README.md#i10). Windows x64, Ryzen 7
7800X3D e Clang 22.1. Linux x86-64 com glibc 2.39, compilação cruzada
e execução no Ubuntu via QEMU TCG. Medições O2. A emulação altera os
tempos e a relação entre operações.

## Consultas sobre colunas

Tempo por consulta em µs. Base com decodificação em memória reutilizada
e redução posterior. Caminho direto com validação de CRC e estrutura,
sem array de saída. Medianas de cinco lotes alternados de 262.144 linhas.
Cada lote repete a consulta 50 vezes no Windows e uma vez na VM.
A contagem FSST compara duas sequências de 16 bytes com prefixo comum.

| Dados | Operação | Windows base | Direto | Ganho | Linux base | Direto | Ganho |
|---|---|---:|---:|---:|---:|---:|---:|
| i64_10bit | count | 1020,43 | 833,54 | 1,224× | 7227,10 | 4773,61 | 1,514× |
| i64_10bit | sum | 1168,49 | 982,96 | 1,189× | 8943,29 | 7278,47 | 1,229× |
| f64_prices | count | 1551,04 | 1487,74 | 1,043× | 9829,93 | 9780,87 | 1,005× |
| f64_prices | sum | 1579,08 | 1497,25 | 1,055× | 11047,40 | 10581,40 | 1,044× |
| i64_constant_blocks | count | 141,83 | 4,20 | 33,753× | 1161,95 | 12,32 | 94,314× |
| i64_constant_blocks | sum | 300,79 | 4,75 | 63,378× | 2455,16 | 14,02 | 175,118× |
| f64_constant_blocks | count | 459,34 | 6,32 | 72,727× | 6634,34 | 26,68 | 248,663× |
| f64_constant_blocks | sum | 488,14 | 166,66 | 2,929× | 7654,94 | 1369,87 | 5,588× |
| fsst | count | 5946,81 | 4949,68 | 1,201× | 62774,75 | 51242,36 | 1,225× |

Os maiores ganhos vieram dos blocos constantes. A soma de f64 mantém
a ordem de adição mesmo nesses blocos. Para preços variados o ganho foi
pequeno. Em i64 uma soma intermediária fora da faixa produz um opcional
vazio. A coluna inteira ainda precisa passar pela validação.

## LZAV 7.2 e LZ4

Blocos brutos de 256 KiB. Medianas de cinco amostras, em MiB/s.
O LZAV exige o tamanho original e integridade externa. Permanece um
experimento isolado. O LZ4 continua disponível na API de produção.

| Plataforma | Dados | Codec | Bytes | Compressão | Descompressão |
|---|---|---|---:|---:|---:|
| Windows | random | lz4 | 263173 | 25157 | 61491 |
| Windows | random | lzav | 262151 | 1305 | 64830 |
| Windows | records | lz4 | 46673 | 3959 | 24191 |
| Windows | records | lzav | 47087 | 1002 | 17142 |
| Linux | random | lz4 | 263173 | 382 | 400 |
| Linux | random | lzav | 262151 | 180 | 368 |
| Linux | records | lz4 | 46673 | 456 | 1029 |
| Linux | records | lzav | 47087 | 186 | 735 |

## Segredo inline e verificação do compilador

O protótipo armazena os 32 bytes do segredo compartilhado dentro de um
proprietário nativo de endereço estável. Continua havendo uma alocação.
Um token com geração identifica o proprietário. A limpeza cobre seu
armazenamento e não se estende a registradores ou cópias do provedor.

O ensaio mede acordo X25519, comparação e descarte. A referência usa
um buffer temporário do OpenSSL. O custo do alocador TN fica fora do
ensaio. No Windows, 9 amostras de 2.048 operações deram 24,01 µs na
referência e 23,94 µs no protótipo. Na VM, 5 amostras de 128 operações
deram 277,49 e 271,17 µs. A diferença pequena não justifica trocar a API.

O atributo optativo `@constant_time` verifica um subconjunto conservador
do código-fonte e emite E3213 fora dele. O IR LLVM da fixture com e sem
o atributo foi igual nas quatro configurações, excluindo comentários
e metadados. Não há garantia de tempo constante no código de máquina.

## Validação

Em cada sistema foram 48 execuções de arquivo e compilador, 56 de
fronteira nativa e 4 de LZAV. Os programas TN cobrem O0 e O2 com e sem GC.
Os testes nativos independentes compartilham a matriz. OpenSSL em O2.
Também passaram 97 testes de parser, 192 de tipos, 6 de catálogo e
3 do verificador. A comparação cobre as fixtures, sem certificar toda a fase.

No Windows reproduziu-se uma falha de limpeza da fixture ZIP em 6 de
260 execuções concorrentes. Para ERROR_DIR_NOT_EMPTY a implementação
tenta remover o mesmo diretório aberto mais três vezes com pausas de
1, 2 e 4 ms. Não percorre os filhos novamente. As 260 repetições passaram
após a correção e um diretório ocupado continuou sendo recusado.
