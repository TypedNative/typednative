# Matriz Linux de std.math

Base `81638839`, LLVM x86-64. A seleção de
[test_math_linux.py](../../scripts/test_math_linux.py) combina os 29
programas `tests/layers/math_*.tn` com os 101 programas de
`tests/vectors` que importam `std.math`. Isso inclui o teste do
intrínseco `trunc`. O [workflow](../../.github/workflows/math-linux.yml)
compila o driver uma vez e separa as três etapas.

| Etapa | Por perfil | Quatro perfis |
| --- | ---: | ---: |
| Escalares com saída verificada | 23 | 92 |
| Escalares com erro aritmético esperado | 4 | 16 |
| Vetores, matrizes, rotações, geometria e câmeras | 52 | 208 |
| Rejeições de compilação, 2 escalares e 49 vetoriais | 51 | 204 |
| Total | 130 | 520 |

Os quatro perfis passaram com GC e sem GC em `-O0` e `-O2`. Os 316
executáveis rodaram no QEMU com Ubuntu 24.04.5 e glibc 2.39. O driver
release no Windows conferiu as 204 rejeições para o alvo Linux. O
workflow hospedado não foi executado nesta validação.

O [executor](../../scripts/math_linux/run.sh) leva as saídas de referência
no próprio pacote. Aceita a diferença de uma quebra de linha final
entre `print` e `println`. Exige stderr vazio nos casos positivos.
Divisão por zero e overflow precisam do código de saída 134 e da
mensagem correspondente de `tn_arith_trap`. O teste negativo de
compilação exige saída 1, nenhum binário, diagnósticos JSON com os
códigos e quantidades esperados e localização primária no arquivo.
Marcadores na linha da chamada também verificam a linha. Os três usos
inválidos em [math_integer_invalid](../../tests/layers/math_integer_invalid.tn)
são conferidos individualmente. Controles com saída, mensagem de erro,
código e linha incorretos falharam como esperado.

## Reprodução

Em Linux x86-64, com Clang e Cargo instalados, use um diretório de
saída novo para a compilação. Depois reutilize `run.sh` para repetir os
testes de execução.

```sh
cargo build --locked --release -p driver --bin tn
python3 scripts/test_math_linux.py --tn target/release/tn --out target/math-linux
sh target/math-linux/run.sh
```

Para executar as etapas separadamente, use `--suite scalars`,
`--suite vectors` e `--suite diagnostics` com diretórios distintos.
A última etapa termina no compilador. Sem filtro, o script inclui as três.

No Windows com o [ambiente de QEMU já provisionado](data-linux.md),
Rust, Clang e Zig 0.15.2, a partir da raiz do checkout e com o driver
release da mesma árvore, use os comandos abaixo. O adaptador é local ao
processo e o cache de runtime fica separado do Clang nativo.

```powershell
$env:ZIG_GLOBAL_CACHE_DIR = "$PWD/target/tls-toolchain/zig-cache"
$env:ZIG_LOCAL_CACHE_DIR = "$PWD/target/tls-toolchain/zig-local"
$env:TN_RUNTIME_CACHE_DIR = "$PWD/target/tn_incr-rt-math-gnu"
$zig = "$PWD/target/tls-toolchain/zig-x86_64-windows-0.15.2/zig.exe"
py -3 -B scripts/test_math_linux.py --tn target/release/tn.exe --zig $zig --target-triple x86_64-unknown-linux-gnu --out target/math-linux
py -3 -B scripts/qemu_linux.py target/math-linux --cpu max,-fma
```

## Divergências isoladas em C

- No Zig 0.15.2 em `-O0`, a ligação inicial incorporava uma implementação
  privada de `fma`. Para `0.5 * F64_MAX - F64_MAX / 2`, ela retornava
  2⁻⁵² em vez de zero. Isso afetava `lerp` com extremos de sinais
  opostos. O [adaptador](../../scripts/math_linux/zig_clang.rs) usa a
  opção `-fno-sanitize=undefined` do [linux-probe](../../scripts/linux-probe.ps1)
  para o Zig. O ELF corrigido importa `fma@GLIBC_2.2.5`. A
  [regressão](../../tests/layers/math_fma.tn) cobre os dois sentidos
  e passou também nos quatro perfis do Windows.
- No QEMU TCG local 11.1.90, após um overflow de ponto flutuante,
  `fmaf(F32_MAX, 2, -F32_MAX)` retornou infinito com CPU `max`.
  O mesmo programa C retornou `F32_MAX` com `max,-fma`, que permite à
  glibc escolher o caminho sem a instrução FMA emulada. Essa opção é
  explícita. A CPU padrão continua `max` e o job nativo usa o processador
  do runner. A falha de emulação com FMA habilitada permanece reproduzível.

As duas correções ficaram no ambiente de teste. A API, a implementação
de `std.math` e as verificações aritméticas do TypedNative foram preservadas.
Os pacotes escalar e vetorial reutilizaram a imagem-base de 32.351.761
bytes. A confirmação conjunta usou os mesmos 316 ELFs por links físicos.
Após o desligamento, tamanho e SHA-256 da base coincidiram com o cache.

### FMA com CPU do host na Fase 64

Ubuntu 24.04.5 x86-64 com glibc 2.39, QEMU com WHPX e CPU `host`
(AMD Ryzen 7 7800X3D). O [controle nativo](../../scripts/math_linux/fma_native.c)
compilado com Clang 18.1.3 executou as instruções de precisão simples e
dupla e chamou `fmaf` e `fma` após overflow. Todos os resultados foram exatos.
O compilador construído no próprio Ubuntu passou em `math_fma` com e sem
GC em `-O0` e `-O2`. A mesma matriz passou no Windows. A divergência anterior
continua específica do caminho TCG testado. A validação local usa
virtualização de hardware e não substitui o registro de uma execução hospedada.
