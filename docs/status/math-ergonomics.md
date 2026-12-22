# Ergonomia de std.math e dos operadores numéricos

Revisão de 17/12/2026 sobre `a7ffadd4` e a árvore local, Windows x64, backend LLVM. Complementa o [levantamento de escopo](math-games-3d.md). Os critérios do [AGENTS.md](../../AGENTS.md#L94) são clareza na chamada mínima e na personalizada, argumentos posicionais distinguíveis, opções tipadas, configuração reutilizável e compatibilidade.

## Implementação da revisão 13

O [registro da Fase 30](phase-30.md) acompanha a validação. As observações nas seções seguintes descrevem a versão anterior à correção.

- As oito primitivas de ponto flutuante validam operandos ainda em inferência e parâmetros genéricos após a definição dos tipos. O LLVM também rejeita operandos escalares incompatíveis antes de emitir uma chamada.
- As 19 primitivas de matemática estão disponíveis por `math.` e pelo prelúdio. As duas grafias usam a mesma definição. O módulo oferece agora 124 nomes canônicos de funções, incluindo as quatro reexportações inteiras anteriores.
- Os construtores curtos e explícitos de vetores e matrizes têm regras comuns de preenchimento, diagonal e ordem por coluna. A diagonal com um escalar é exclusiva de matrizes quadradas.
- E2701 em `std.math` sugere uma assinatura e indica o argumento incompatível quando identificado. E0301 distingue literais inteiros em contexto de ponto flutuante e explica a multiplicação por vetor coluna. E3004 sugere a função livre em acessos como `v.length()`.
- A conclusão de código agrupa funções sobrecarregadas. Um prefixo específico, como `math.round_to_`, revela as variantes. As chamadas existentes continuam disponíveis.

## Auditoria original

**Parecer geral** — A API segue bem esses critérios nas operações usuais e nas configurações de câmera, arredondamento e tolerância. O risco mais grave é aceitar inteiros por engano nas primitivas de ponto flutuante. A maior dificuldade de uso é descobrir a grafia de uma operação e corrigir um argumento incompatível.

## P0 — Impedir chamadas com tipo incorreto

Reprodução mínima, sem importar módulos.

```tn
function main(): void {
    println(tan(9));
}
```

Trocar a função na mesma chamada e executar `tn check`, `tn build` e, quando gerado, o executável. Os resultados foram os mesmos em `-O0` e `-O2`, com GC e com `--no-gc`.

| Expressão | Verificação | Compilação e execução por configuração |
| --- | --- | --- |
| `tan(9)` | Aceita | Compila e imprime `0` no ambiente testado |
| `sqrt(9)`, `sin(9)`, `cos(9)`, `floor(9)`, `ceil(9)`, `round(9)`, `trunc(9)` | Aceitas | As sete falham com E0803 na validação do LLVM |

O IR emitido para `tan(9)` evidencia a incompatibilidade entre a assinatura e a chamada. O resultado observado é acidental.

```llvm
declare float @tn_tan_f32(float) nounwind nosync
%t0 = call i32 @tn_tan_f32(i32 9)
```

Nos controles em `-O2 --no-gc`, `4 + 5` reproduziu o problema. Uma variável `i32` e `ivec2(9)` receberam E3001 como previsto. Os oito casos com `9.0` funcionaram, incluindo `tan(9.0)` com resultado `-0.452316`.

O [verificador](../../crates/ty/src/check/simd.rs#L434) aceita um elemento ainda em inferência. A [escolha do tipo padrão](../../crates/ty/src/cx.rs#L353) pode fixá-lo em `i32` depois. O [gerador LLVM](../../crates/codegen-llvm/src/body.rs#L4269) chega a chamar a [função nativa](../../crates/runtime-c/src/lib.rs#L8742) com tipo incompatível. A [Fase 30](../plans/phase-30-vectors-matrices.md#L137) restringe essas primitivas a ponto flutuante.

**Próxima alteração recomendada** — Revalidar a restrição após a inferência, antes da geração de código. Para um inteiro, emitir E3001 no argumento e sugerir `9.0` ou conversão explícita. Proteger também o backend contra assinaturas incompatíveis. Testar literais, expressões, variáveis, genéricos e os caminhos válidos de `f32`, `f64`, vetores e SIMD. A aceitação exige concordância entre verificação e compilação nas quatro configurações.

## P1 — Tornar as chamadas previsíveis

| Problema observado | Recomendação compatível |
| --- | --- |
| `sqrt(9.0)`, `sin(x)`, `min(a,b)`, `clamp(x,lo,hi)`, `dot(a,b)` e `normalize(v)` são globais. A grafia com `math.` produz E0201, embora `math.cbrt`, `math.asin` e `math.distance` exijam o módulo. | Mostrar as primitivas globais junto das funções relacionadas no manual e sugerir a chamada correta no erro. Avaliar nomes qualificados adicionais somente se preservarem a identidade da primitiva e o caminho SIMD. |
| `math.pow(2.0, 3)` dá E2701. `math.powi(2.0, 3)` retorna 8. `math.round_to(1.25, 1)` e `math.approx_equal(a, b, 0.02)` também recebem o erro genérico. | No [diagnóstico de sobrecarga](../../crates/ty/src/check/extension.rs#L150), apontar o argumento e mostrar a assinatura mais próxima. Sugerir `powi`, o modo de arredondamento ou `math.tolerance().absolute(0.02)`, conforme o caso. |
| `vec3(1, 2, 3)` e `vec3(1.0) * 2` mostram tipo encontrado `_`. `v.length()` é interpretado como [swizzle inválido](../../crates/ty/src/check/field.rs#L172). | Identificar o literal inteiro e mostrar `1.0` ou `2.0`. Para o método conhecido, sugerir `length(v)`. Preservar os erros de swizzles de fato inválidos. |
| `mat2(1.0, 2.0, 3.0, 4.0)` falha com E0307. `mat<f32, 2, 2>` aceita os mesmos valores por coluna. `mat3(1.0)` cria a diagonal e `vec3(0.0)` replica o valor. As grafias explícitas `mat<f64, 3, 3>(1.0)` e `vec<f64, 3>(0.0)` falham com E0307. | Alinhar os [construtores](../../crates/ty/src/check/simd.rs#L648) por forma e tipo. Manter a ordem por coluna e testar com valores assimétricos. Até lá, indicar as formas aceitas no erro. |
| O [gerador](../../crates/resolve/src/stdlib/math.rs#L93) usa `lerp(start, end, t)` para escalares e `lerp(a, b, c)` para vetores. O mesmo ocorre em `fma` e `degrees`. É possível chamar diretamente `math.approx_equal_f32x3_vv_cols3`. | Propagar nomes semânticos às variantes geradas. Priorizar o nome canônico na [conclusão de código](../../crates/analysis/src/completion.rs#L1628), mantendo as variantes explícitas acessíveis. A quantidade de itens visíveis em um editor não foi medida. |

## P2 — Reduzir ambiguidades sem alterar a semântica

- **Intervalos.** `math.remap(0.25, 0.0, 1.0, 4.0, 8.0)` produz 5. Mover o valor para o fim também compila e altera o resultado. A linguagem rejeita `value:` nessa chamada. Preservar a ordem atual e mostrar a alternativa abaixo. Considerar intervalos nomeados se houver reutilização frequente.
- **Unidades e precisão.** Explicitar radianos em trigonometria e a ordem `atan2(y, x)`. Em `math.Perspective.vertical`, o exemplo com `math.PI_F32 / 2.0` funciona. Usar `math.PI` ali produz E0301 por misturar precisões.
- **Casos inválidos.** Documentar por família quando há erro, opcional, zero ou NaN. Uma tolerância absoluta negativa é aceita e pode fazer até valores iguais falharem na comparação. Explicar a política antes de alterá-la. Mostrar também a ordem exigida pelos limites de `clamp`.
- **Exemplos curtos.** Começar com `math.approx_equal(a, b)`, depois mostrar a tolerância reutilizável. Usar `math.camera(.Vulkan)`, `math.ease(t, .Quad, .InOut)` e `math.round_to(1.25, 1, .HalfEven)` antes das formas com enums qualificados.

```tn
let t = math.inverse_lerp(in_start, in_end, value);
let result = math.lerp(out_start, out_end, t);
```

## O que preservar

| Área | Avaliação |
| --- | --- |
| Aritmética, precedência e bits | `5 / 2` dá 2, `5.0 / 2` dá 2.5, `-7 % 3` dá -1 e `math.rem_euclid(-7, 3)` dá 2. `2 ^ 3` é XOR e resulta em 1. `**` é rejeitado. Mostrar `pow` e `powi` ao lado dessa distinção. |
| Inteiros, conversões e arredondamento | As famílias `checked_*`, `wrapping_*`, `saturating_*`, as conversões explícitas e `??` tornam a política legível. Mostrar o tipo nos exemplos de overflow. `round(2.5)` dá 3 e o modo `.HalfEven` com zero casas dá 2. |
| Vetores e SIMD | `v * w` é componente a componente. `dot`, `cross`, `w.xy = w.yx`, escalares dos dois lados da multiplicação vetorial e reduções de máscaras com `any` e `all` são claros. Explicar que `simd<i32, 2>(1, 2) + 1` é rejeitado mesmo que `max` aceite o escalar. |
| Matrizes, rotações e transformações | Manter `m * v` e documentar a ação por coluna. Para `v * m`, explicar a convenção. A ordem altera o cálculo. Preservar `math.approx_equal` para matrizes, `Quat.then`, TRS e a distinção entre pontos, direções e normais. |
| Curvas, câmera e geometria | Enums para modos e configurações reutilizáveis em `Camera`, `Perspective` e `Viewport` evitam séries de flags. Manter as primitivas geométricas existentes e deixar a simulação de física para o motor dedicado. |

## Cobertura da revisão

Inspeção da saída de [math::source()](../../crates/resolve/src/stdlib/math.rs) e das [reexportações](../../crates/resolve/src/lower.rs#L188). São 95 grupos com 926 variantes, seis funções independentes e quatro reexportações, totalizando 105 nomes canônicos de funções. Há também 24 structs com 136 métodos, oito enums e 15 constantes. As variantes incluem especializações por tipo e dimensão. Só `approx_equal` reúne 52.

Além do inventário, foram verificadas 60 expressões de uso, programas de execução com operadores e os oito casos do P0 nas quatro configurações. A revisão cobre a superfície pública e uma amostra de comportamento. Não houve execução integral da suíte nem validação numérica de cada especialização.
