# Matemática no TypedNative e std.math

Revisão de 16/12/2026, com os P0 em `624884ae`, as primeiras funções do P1 em `a3a61811`, geometria e ponto flutuante em `2e810c42` e inteiros e bits na árvore local. As tabelas de problemas e a validação inicial registram o comportamento anterior às correções.

## Operações disponíveis

Além de [`std.math`](../../crates/resolve/src/std_math.tn), o [prelúdio](../../crates/resolve/src/prelude.rs) oferece 12 funções escalares e por componente. `core.numeric` fornece `numeric_add_u64`.

| Grupo | Funções sem import | Comportamento |
| --- | --- | --- |
| Magnitude e limites | `abs`, `min`, `max`, `clamp` | Inteiros e floats. `clamp(x, lo, hi)` vira `min(max(x, lo), hi)`. Com limites invertidos, `clamp(3.5, 4.0, 2.0)` retornou `2.0`. |
| Raiz | `sqrt` | Elemento de ponto flutuante. |
| Trigonometria | `sin`, `cos`, `tan` | Argumentos em radianos. |
| Arredondamento | `floor`, `ceil`, `trunc`, `round` | Preservam o tipo de ponto flutuante. Respectivamente para baixo, para cima, para zero e para o mais próximo com empates afastados de zero. |

`round(2.5)` deu `3` e `round(-2.5)` deu `-3`. Para `-2.5`, `floor` deu `-3`, `ceil` e `trunc` deram `-2`. `round(x, 2)` falha com `E0307` e `(2.5).round()` com `E0302`. A forma válida para obter um inteiro opcional é `try_cast<i32>(round(x))`.

### Escalares, operadores e conversões

| Área | Superfície existente |
| --- | --- |
| Tipos | `i8/i16/i32/i64`, `u8/u16/u32/u64`, `isize/usize` da largura do ponteiro, `f32/f64`. Promoção implícita exata e tipo comum sem perda quando existe. |
| Aritmética | `+`, `-`, `*`, `/`, `%`, negação e atribuições compostas. Inteiros dividem em direção a zero, `-7 % 2` vale `-1`. O LLVM também gera `frem` para floats escalares, `5.5 % 2.0` deu `1.5`. |
| Comparações e bits | `== != < <= > >=`, `&`, `\|`, `^`, `~`, `<<`, `>>` e compostos aplicáveis. `^` é XOR. Não há operador de potência. |
| Falhas aritméticas | Overflow de inteiros escalares em constantes gera `E0314`. Em execução há verificação de overflow, divisão inteira por zero, `MIN / -1` e deslocamento fora da largura. Há regras específicas para SIMD. |
| Aritmética explícita | `wrapping_add` e `wrapping_mul` em escalares inteiros, `saturating_add` e `saturating_sub` em inteiros escalares e SIMD. São funções, também usadas em reduções. `std.math` também permite chamar as quatro funções e oferece as demais políticas de inteiros. |
| Conversões | `try_cast<T>` tenta converter exatamente e retorna opcional. `wrapping_cast` aplica módulo e `saturating_cast` limita ao intervalo nos pares suportados. `round_cast<F>` converte para float aceitando o arredondamento da representação de destino, com empate para par no estreitamento. `widen` e `narrow` mudam uma largura na mesma família, inclusive em SIMD. |

Referências de [sintaxe](../../manual/01-syntax.md), [tipos](../../manual/02-types.md), [chamadas](../../crates/ty/src/check/call.rs) e [conversões de largura](../../crates/ty/src/check/mod.rs).

### Vetores, matrizes e paralelismo

| Área | Superfície existente |
| --- | --- |
| Vetores | `vec<T,N>`, atalhos `vec2/3/4`, `ivec2/3/4` e `uvec2/3/4`, seleção e reordenação de componentes, escalar distribuído entre componentes, `+ - * /`, negação e igualdade do vetor inteiro. Sem resto, bits ou ordenação entre vetores. |
| Geometria | `dot`, `cross` em três componentes e `length_squared` admitem inteiros e floats. `length` e `normalize` exigem floats. |
| Matrizes | `mat<T,R,C>`, `mat2/3/4`, construção por colunas ou diagonal, soma, subtração, multiplicação matriz-vetor e matriz-matriz, escala, divisão por escalar e `transpose`. |
| SIMD | `simd<T,N>`, `mask<N>`, aritmética por componente, comparações por posição, operações de bits e deslocamentos inteiros. Soma, subtração e multiplicação inteiras modulares. Divisões e deslocamentos inválidos têm verificações. |
| Máscaras e reduções | `select`, `any`, `all`, `none`, `reduce_add`, `reduce_min`, `reduce_max`, `reduce_and`, `reduce_or`. As duas últimas exigem inteiros pela especificação. Reduzir um vetor a um valor difere de aplicar `min(a,b)` a dois vetores. |
| Movimento de dados | `shuffle`, `simd_load`, `simd_store`, `gather` e `scatter`. |
| Concorrência | `let reduce … with …` para combinações paralelas, `core.atomic.Atomic<T>` com `fetch_add` e `fetch_sub` em inteiros. |

O [verificador](../../crates/ty/src/check/simd.rs) trata `vec` e `simd` como tipos distintos. Na [conversão para HIR](../../crates/hir/src/lower.rs), `lower_component_math` avalia cada argumento de `vec` uma vez e expande por componente. `simd` segue o caminho geral. Ver [Fase 30](../plans/phase-30-vectors-matrices.md) e [Fase 31](../plans/phase-31-explicit-simd.md).

### Funcionalidades relacionadas

- `core.cmp` oferece ordenação com NaN após números em `compare`. Os operadores de ponto flutuante mantêm comparações IEEE. `min` e `max` têm tratamento especial para o sinal do zero.
- `core.parse.FromText` lê números. [`std.locale`](../../crates/resolve/src/std_locale.tn) oferece `fixed(value, places)` de 0 a 18 casas e retorna texto ou erro. [`std.json`](../../crates/resolve/src/std_json.tn) possui validação de finitude para serialização. Esses usos podem compartilhar uma rotina numérica futura.
- A classificação está disponível por `math.is_nan` e funções relacionadas.

## Problemas reproduzidos antes das correções

| Caso | Evidência local | Origem e ação |
| --- | --- | --- |
| `abs` sem sinal | `let u: u32 = 4294967295;` seguido de `abs(u)` devolveu `1`. Mesmo resultado para o primeiro componente de `vec<u32,2>` e `simd<u32,2>` com o mesmo valor. | O [LLVM](../../crates/codegen-llvm/src/body.rs) seleciona `llvm.abs` também para inteiros sem sinal. Usar identidade sem repetir avaliação. |
| Mínimo assinado | `abs(-2147483648)` retornou `-2147483648`. | O LLVM usa `i1 false`. Definir o caso explicitamente. Recomendo alinhar a operação escalar à regra de overflow e documentar a política vetorial. |
| Precisão no C | Para `let x: i64 = -16777217;`, `abs(x)` retornou `16777216` no C e `16777217` no LLVM, em `-O0` e `-O2`. | O [backend C](../../crates/codegen-c/src/body.rs) congelado usa `tn_abs_f32` para inteiros. Evitar conversão por float. C suporta apenas o modo com GC. |
| Tipos inválidos | `tn check` aceitou `abs(true)`, `abs("xyz")`, `abs(mat2(1.0))`, `min(true,false)`, `max(false,true)` e `clamp(true,true,false)`. | Conferir tipo numérico e forma em `check_vec_math_builtin`. A igualdade de tipos dos operandos não garante que sejam numéricos. |
| Redução de floats por bits | `reduce_and(simd(1.0,2.0))` e `reduce_or(simd(1.0,2.0))` passam na verificação e falham com `E0803` no build. | Exigir elemento inteiro no verificador. |
| Limites em SIMD | `min(simd(1,2),simd(3,4))` e a variante com floats falham com `E0803` em `-O0` e `-O2`. `max` e `clamp` inteiros também falharam em `-O0`. | O IR de `min` usa `llvm.minnum.f32` com vetor e compara um vetor com `0.0` escalar. Selecionar a operação pelo elemento, sinal e largura. Usar máscara e constantes vetoriais para os zeros. |
| Tangente em SIMD | `tan(simd(0.0,1.0))[1]` retornou `0` em `-O0` e `1` em `-O2`. O esperado é aproximadamente `1.5574077`. | O IR chama `tn_tan_f32` escalar com vetor de dois `f64`. Emitir chamada escalar por posição ou rotina vetorial compatível. Verificar também os sufixos de `sin`, `round`, `sqrt` e `abs`, observados como `.f32` com operandos vetoriais `f64` mesmo em exemplos com resultado correto. |

O [runtime C](../../crates/runtime-c/src/lib.rs) tem funções escalares `tn_*_f32` e `tn_*_f64`. No LLVM há intrínsecos para várias operações, inclusive `llvm.round`. O uso da função externa para `tan` exige uma assinatura compatível com o argumento real.

## Trabalho recomendado

### P0 concluído

1. O compilador valida operandos numéricos e reduções por bits, mantém `abs` sem sinal como identidade e detecta overflow do mínimo assinado. A expansão de [operações por componente](../../crates/hir/src/lower.rs) inclui `simd` e avalia cada argumento uma vez. [Regressão de limites](../../tests/vectors/simd_math_components.tn) e [tangente](../../tests/vectors/simd_tan.tn).
2. [`std.math`](../../crates/resolve/src/std_math.tn) exporta constantes de ambas as larguras e classificação IEEE, incluindo o sinal de zero. [Testes de constantes e classificação](../../tests/layers/math_constants.tn).
3. `round_to` preserva a largura e recebe `RoundingMode`. O [runtime](../../crates/runtime-c/src/std_math.c) usa o significando binário exato e inteiros de tamanho limitado na pilha. [Testes de arredondamento](../../tests/layers/math_round_to.tn) e [API no manual](../../manual/09-stdlib.md#mathematics).

Na validação local passaram 19 programas em cada combinação de LLVM, GC ligado ou desligado e `-O0` ou `-O2`. Quatro entradas negativas produziram os diagnósticos esperados. O backend C passou os quatro casos de regressão de operações em ambos os níveis com GC. Os dois programas da biblioteca também passaram no C em `-O2`. As suítes Rust de resolução e tipos e os testes selecionados de geração de código passaram. Na verificação adicional do runtime, 59.935 resultados foram comparados com arredondamento decimal do valor binário de entrada, sem diferenças observadas.

### P1 — funções disponíveis em f32 e f64

| Grupo | API e testes |
| --- | --- |
| [Potências](../../tests/layers/math_powers.tn) | `pow`, `powi` com expoente `i32` e `cbrt` para raízes reais, inclusive de valores negativos |
| [Exponenciais](../../tests/layers/math_exponentials.tn) | `exp` e `exp2` com cobertura de overflow e subnormais |
| [Logaritmos](../../tests/layers/math_logarithms.tn) | `ln`, `log2` e `log10` com tratamento dos dois zeros, valores negativos, infinitos e NaN |
| [Trigonometria inversa](../../tests/layers/math_inverse_trig.tn) | `asin`, `acos`, `atan` e `atan2(y, x)` em radianos com testes dos quatro quadrantes |

O [manual](../../manual/09-stdlib.md#powers-exponentials-logarithms-and-inverse-trigonometry) descreve os domínios e os resultados especiais. As funções usam a biblioteca matemática da plataforma. A conversão do expoente `i32` para `f64` em `powi` preserva a paridade inclusive para bases `f32`.

Na validação local em Windows x64, os 23 programas da matriz LLVM passaram nas quatro combinações de GC e otimização (`-O0` e `-O2`), totalizando 92 execuções. Os quatro programas novos passaram também em C com GC nos dois níveis. Os cinco testes negativos produziram os diagnósticos esperados, incluindo [expoente fracionário em powi](../../tests/layers/math_powi_float_exponent.tn). Passaram ainda 140 testes de resolução e 19 testes selecionados de geração de código.

### P1 — geometria e operações de ponto flutuante disponíveis

| Grupo | API e testes |
| --- | --- |
| Geometria | [`hypot`](../../tests/layers/math_hypot.tn) evita overflow e underflow dos quadrados intermediários. [`degrees` e `radians`](../../tests/layers/math_angles.tn) convertem ângulos nos dois sentidos, inclusive em [vetores de 2 a 4 componentes](../../tests/vectors/vector_degrees.tn). |
| Sinal e fração | [`signum`](../../tests/layers/math_signum.tn), [`copysign`](../../tests/layers/math_copysign.tn) e [`fract`](../../tests/layers/math_fract.tn) cobrem zeros com sinal, infinitos e NaN. |
| Cálculo | [`fma`](../../tests/layers/math_fma.tn) faz um único arredondamento. [`lerp`](../../tests/layers/math_lerp.tn) preserva os extremos e permite extrapolar. |
| Comparação | [`approx_equal`](../../tests/layers/math_approx_equal.tn) aceita tolerâncias absoluta e relativa reutilizáveis com `math.tolerance()` em escalares, vetores e [matrizes](../../tests/vectors/matrix_approx_equal.tn). O [manual](../../manual/09-stdlib.md#geometry-and-floating-point-utilities) descreve os padrões. |

Na matriz local do Windows x64, os 31 programas passaram nas quatro combinações LLVM com e sem GC em `-O0` e `-O2`. Em `-O2 --no-gc`, dois builds falharam inicialmente ao substituir o executável compartilhado do teste (erro 5 do Windows). `hypot` e `approx_equal` passaram em três repetições cada com arquivos de saída distintos. No backend C, os oito programas novos passaram com GC em ambos os níveis. Também passaram os cinco testes de diagnóstico, 140 testes de resolução e 19 testes selecionados de geração de código.

### P1 — inteiros e bits concluídos na árvore local

As [sobrecargas de inteiros](../../crates/resolve/src/stdlib/math.rs) são geradas ao importar `std.math` e preservam o tipo da entrada, salvo as magnitudes sem sinal e as contagens em `u32`. A largura de `isize` e `usize` vem do alvo. O [manual](../../manual/09-stdlib.md#integer-arithmetic-and-bits) mostra os contratos das operações.

| Grupo | Entrega e regressão |
| --- | --- |
| [Aritmética verificada](../../tests/layers/math_checked.tn) | `checked_add/sub/mul/div/rem/abs/neg` devolvem opcionais. Divisor zero e overflow produzem `none`. |
| [Modular](../../tests/layers/math_wrapping.tn) e [saturação](../../tests/layers/math_saturating.tn) | Famílias `wrapping_*` e `saturating_*`. As quatro primitivas do prelúdio são reexportadas por identidade. |
| [Divisão](../../tests/layers/math_euclid.tn) | `div_euclid`, `rem_euclid`, `div_ceil` e versões verificadas. |
| [Magnitude e divisibilidade](../../tests/layers/math_gcd_lcm.tn) | `unsigned_abs`, `gcd`, `lcm` e `checked_lcm`. O MMC divide antes de multiplicar e aceita zero. |
| [Bits](../../tests/layers/math_bits.tn) | `count_ones`, `count_zeros`, `leading_zeros`, `trailing_zeros`, `rotate_left`, `rotate_right`, `reverse_bits` e `swap_bytes`. |

A resolução de [literais em sobrecargas](../../tests/overload/integer_literal_context.tn) preserva o tipo das variáveis e usa `i32` como padrão na ausência de contexto. [Empates reais](../../tests/overload/integer_tie.tn) continuam produzindo `E2702`. As correções no backend C cobrem sinal e saturação de [inteiros do tamanho de ponteiros](../../tests/layers/math_pointer_integer.tn), multiplicação modular estreita e a geração de código para a [redução paralela](../../tests/parallel/wrapping_reduce.tn).

Validação Windows x64 com LLVM em `-O0` e `-O2`, com e sem GC. Passaram 44 programas por configuração, incluindo [todos os pares de i8 e u8](../../tests/layers/math_exhaustive_byte.tn), que totalizam 131.072 combinações por execução. Os seis testes negativos de matemática e módulos, os 18 programas de sobrecarga, os 332 testes de resolução e tipos e os 29 testes selecionados de geração de código passaram. Em C com GC passaram oito programas em cada nível, além de seis comparações C/LLVM. A matriz de 32 bits permanece sem validação em execução.

### P2 — ampliar quando houver demanda

- Precisão e funções especializadas como `expm1`, `log1p`, `next_up/down`, decomposição de float, hiperbólicas, funções especiais e somas compensadas.
- Determinante e inversa já estão disponíveis para matrizes quadradas de ordem 2 a 4. A [auditoria de jogos e engines 3D](math-games-3d.md) separa matemática, recursos gráficos e consultas do motor de física. A [paridade de graus e comparação aproximada](phase-30.md#math-parity) foi concluída.
- Permanecem em aberto a resolução de sistemas, outras operações de álgebra linear avançada e extensões SIMD guiadas por medições.
- `Decimal` depende de uma necessidade de representação exata em base dez. `BigInt` depende de inteiros além da largura nativa. São projetos separados, dispensáveis para começar `std.math`. A distinção relevante é a representação numérica, independentemente de compilação ou interpretação.

## Validação do levantamento inicial

Os dez programas abaixo foram compilados com LLVM em `-O2 --no-gc`. Todos terminaram com código zero e saída igual à respectiva `.expected`, desconsiderando a quebra de linha final.

- Em [tests/vectors](../../tests/vectors), `math`, `math_componentwise`, `int_builtins`, `matrices`, `simd`, `simd_int_wrap_and_valid_ops`, `saturating` e `eval_once_builtins`.
- Em [tests/layers](../../tests/layers), `math_trunc` e `cast_round`.

Os casos adicionais da tabela foram verificados separadamente com `tn check`, `tn check --emit-llvm` e builds locais. O programa escalar com `abs(u32)` e arredondamentos foi repetido em LLVM com e sem GC, em `-O0` e `-O2`. Para reproduzir os casos de SIMD basta imprimir a posição indicada ou a primeira posição do resultado em `function main(): void`. A suíte completa e a matriz de todas as plataformas ficam para a implementação das correções.
