# Matemática para jogos e engines 3D

Auditoria de 16/12/2026 sobre `8006249b` e a árvore local. O [status da Fase 30](phase-30.md) registra as entregas anteriores. A decisão de projeto é usar um motor de física dedicado.

**Conclusão.** O excesso está no escopo do módulo único e na fila de trabalho proposta. O compilador reconhece vetores, matrizes e operações numéricas. As consultas geométricas são funções da biblioteca em TypedNative. A biblioteca já inclui algoritmos especializados para testar pares de volumes. Ampliar essa parte até selecionar malhas, resolver contatos e simular movimento duplicaria responsabilidades do motor.

## Onde cada operação é implementada

| Camada | O que há hoje | Limite recomendado |
| --- | --- | --- |
| Linguagem e prelúdio | [Tipos e operações](../../crates/ty/src/check/simd.rs) e [geração de HIR](../../crates/hir/src/lower.rs) para operadores, construção, índices, swizzles, matrizes e SIMD. Incluem `abs`, `min`, `max`, `clamp`, `sqrt`, `sin`, `cos`, `tan`, `floor`, `ceil`, `round`, `trunc`, `dot`, `cross`, `length`, `length_squared`, `normalize`, `normalize_or_zero` e `transpose`. | Manter semântica de tipos, layout e primitivas numéricas. Nenhuma regra nova de compilador para física. |
| Runtime | [Implementação nativa](../../crates/runtime-c/src/std_math.c) para funções numéricas, classificação, arredondamento e bits. | Manter suporte numérico independente de cena, câmera e colisores. |
| Biblioteca embutida | O [gerador](../../crates/resolve/src/stdlib/math.rs) monta código TypedNative de `std.math`. Ele inclui [geometria](../../crates/resolve/src/std_math_geometry.tn), [câmera](../../crates/resolve/src/std_math_projection.tn) e [curvas](../../crates/resolve/src/std_math_curves.tn). Algumas fórmulas vetoriais são geradas por código Rust. | Manter a API compatível. Considerar separar por domínio e importar sob demanda apenas se houver benefício medido. |
| Aplicação e motores | A aplicação escolhe a câmera, o sistema de coordenadas e o motor. | A engine gráfica controla a seleção visual e o descarte de objetos. O motor de física controla as consultas ao mundo físico, os filtros, o contato e a simulação. |

O [registro de módulos](../../crates/resolve/src/stdlib.rs) usa `LazyLock`. Quando `std.math` é solicitado, o [carregador](../../crates/resolve/src/loader.rs) recebe uma única fonte. Mesmo o import que só usa `math.pow` inclui a fonte da geometria. Na auditoria, a saída de `math::source()` em UTF-8 com quebras LF ocupou 309.037 bytes. Câmeras e geometria juntas somaram 51.886 bytes (16,8%). Essas medidas descrevem o texto entregue ao frontend. Não permitem deduzir tempo de compilação nem tamanho do executável.

## Decisão por prioridade

- **P0** — encerrar a expansão de física no compilador e em `std.math`. Preservar as APIs entregues e os testes. Não há bloqueio demonstrado no compilador para usar um motor externo. A limitação de precisão abaixo é local à geometria e continua registrada.
- **P1** — concluídos `degrees(v)` e `approx_equal` de matrizes com `Tolerance`, sem alterar os operadores da linguagem. Para integração com o motor escolhido, testar a conversão de posição, rotação, escala, unidades e orientação dos eixos no adaptador. Conferir alinhamento, tamanho e passo de `vec3` e matrizes antes de compartilhar buffers.
- **P2** — se a importação se tornar um gargalo, medir um programa escalar, um de álgebra linear e um de câmera com e sem cache. Avaliar módulos opcionais para câmera, geometria e animação preservando os caminhos atuais e a identidade dos tipos. A divisão só reduz o custo de importação se o carregador puder evitar dependências não usadas.

**Escopo da stdlib** — a [paridade de graus e comparação aproximada](phase-30.md#math-parity) foi concluída em 17/12/2026. Os números de tamanho e de sobrecargas da auditoria referem-se ao commit anterior. Para vetor-linha, `transpose(m) * v` já expressa o produto. Não há necessidade demonstrada de novos operadores.

### Responsabilidades que ficam fora da fila de std.math

- **Motor de física** — corpos rígidos, colisores de cápsula e caixa orientada, estruturas espaciais de colisão, consultas de raio contra a cena, máscaras de colisão, contatos e normais de impacto, varredura de volumes, tempo de impacto, atrito, restituição, juntas e integração temporal.
- **Engine gráfica ou editor** — construir o raio de seleção da tela, escolher objetos e faces de uma malha, ajustar a câmera, atualizar volumes da cena e organizar o descarte em lote. Um editor pode selecionar triângulos visíveis sem colisor físico. O adaptador escolhe a consulta conforme a finalidade.
- **Animação** — reprodução, relógio, repetição, eventos e trajetórias a velocidade constante. A biblioteca pode fornecer o valor de uma curva para um parâmetro dado.

## Inventário auditado

Conferência da fonte gerada, do [resolvedor](../../crates/resolve/src/lower.rs) e dos arquivos `std_math*.tn`. A contagem agrupa todas as variantes de tipo e dimensão de cada operação. Não soma os nomes auxiliares de implementação como operações independentes.

### 105 nomes de operações

Há 95 conjuntos de sobrecargas, seis funções independentes e quatro reexportações do prelúdio (`wrapping_add`, `wrapping_mul`, `saturating_add` e `saturating_sub`). O gerador emitiu 884 funções para os conjuntos de sobrecargas. A tabela cobre os 105 nomes de uso geral.

| Família | Operações | Recomendação |
| --- | --- | --- |
| Números e arredondamento | `is_nan`, `is_infinite`, `is_finite`, `signbit`, `round_to`, `signum`, `copysign`, `fract` | Manter. |
| Funções elementares | `pow`, `powi`, `cbrt`, `exp`, `exp2`, `ln`, `log2`, `log10`, `asin`, `acos`, `atan`, `atan2`, `hypot`, `degrees`, `radians`, `rsqrt` | Manter. |
| Precisão e limites | `tolerance`, `approx_equal`, `fma`, `lerp`, `inverse_lerp`, `remap`, `saturate`, `step`, `smoothstep`, `smootherstep` | Manter. |
| Inteiros verificados | `checked_add`, `checked_sub`, `checked_mul`, `checked_div`, `checked_rem`, `checked_neg`, `checked_abs` | Manter. |
| Inteiros modulares e saturação | `wrapping_add`, `wrapping_mul`, `wrapping_sub`, `wrapping_neg`, `wrapping_abs`, `wrapping_div`, `wrapping_rem`, `saturating_add`, `saturating_sub`, `saturating_mul`, `saturating_neg`, `saturating_abs`, `saturating_div` | Manter também as quatro reexportações. |
| Divisão e teoria dos números | `div_euclid`, `rem_euclid`, `div_ceil`, `checked_div_euclid`, `checked_rem_euclid`, `checked_div_ceil`, `unsigned_abs`, `gcd`, `lcm`, `checked_lcm` | Manter. |
| Bits | `count_ones`, `count_zeros`, `leading_zeros`, `trailing_zeros`, `reverse_bits`, `swap_bytes`, `rotate_left`, `rotate_right` | Manter. |
| Vetores | `distance_squared`, `distance`, `direction_to`, `limit_length`, `move_toward`, `angle_to`, `signed_angle_to` | Manter. São operações entre valores, sem simulação temporal. |
| Superfícies | `faceforward`, `reflect`, `refract`, `slide`, `project_onto` | Manter. A resposta física de contato cabe ao motor. |
| Álgebra linear | `determinant`, `try_inverse`, `affine_inverse`, `orthonormalize`, `transform_normal`, `transform_point`, `transform_direction` | Manter. |
| Rotações e transformações | `slerp`, `compose_trs`, `decompose_trs` | Manter com quaternions e TRS. |
| Curvas paramétricas | `quadratic_bezier`, `cubic_bezier`, `hermite`, `catmull_rom` | Manter as fórmulas. A animação ao longo do tempo cabe à engine. |
| Temporização | `ease` | Especializado em animação. Preservar a API e evitar ampliar o catálogo no módulo geral. |
| Câmeras e perfis gráficos | `camera`, `look_at`, `perspective`, `orthographic`, `project`, `unproject` | Uso gráfico. Candidato a módulo opcional com as configurações de câmera. |

### 69 métodos por tipo e nome

As versões de 64 bits repetem as assinaturas de 32 bits com a precisão correspondente. Contando ambas, são 136 declarações em 24 structs. Há também 15 constantes numéricas e oito enums. `RoundingMode` é numérico, `Easing` e `EaseMode` tratam de animação e os demais configuram a câmera (`GraphicsApi`, `Handedness`, `DepthRange`, `DepthMode`, `YFlip`).

| Tipo | Métodos, incluindo construtores nomeados | Domínio |
| --- | --- | --- |
| `Tolerance` | `absolute`, `relative` | Núcleo numérico |
| `Quat` | `identity`, `from_xyzw`, `xyzw`, `normalized`, `from_axis_angle`, `from_to`, `conjugate`, `inverse`, `rotate`, `then`, `slerp`, `to_mat3` | Álgebra linear |
| `Trs` | `identity`, `to_mat4` | Transformações |
| `PlanarTrs` | `identity`, `to_mat3` | Transformações |
| `Camera` | Campos de configuração | Configuração gráfica |
| `Perspective` | `vertical`, `planes`, `infinite` | Câmera |
| `Orthographic` | `bounds`, `planes` | Câmera |
| `Viewport` | `size`, `at`, `depth` | Câmera |
| `Ray` | `new`, `origin`, `direction`, `at`, `closest_point`, `distance_to` | Geometria |
| `Plane` | `from_point`, `from_points`, `normal`, `constant`, `intersects_plane`, `signed_distance`, `distance_to`, `closest_point`, `intersect_ray` | Geometria |
| `Aabb` | `from_corners`, `minimum`, `maximum`, `contains`, `closest_point`, `distance_to`, `intersect_ray`, `intersects_aabb`, `intersects_plane` | Geometria e visibilidade |
| `Sphere` | `new`, `center`, `radius`, `contains`, `closest_point`, `distance_to`, `intersect_ray`, `intersects_sphere`, `intersects_plane`, `intersects_aabb` | Geometria e visibilidade |
| `Frustum` | `from_matrix`, `contains`, `intersect_ray`, `closest_point`, `distance_to`, `intersects_aabb`, `intersects_sphere`, `intersects_plane`, `intersects_frustum` | Visibilidade |

**Fronteira da geometria.** `Ray.at`, projeções em planos, pontos mais próximos e testes simples de contenção servem a editores, renderização e ferramentas. `reflect`, `refract` e `slide` calculam vetores, sem massa, impulso ou material. Os testes exatos entre volumes, especialmente `Frustum.intersects_frustum`, `Frustum.intersects_aabb` e a busca de ponto mais próximo por arestas, são os candidatos mais fortes a isolamento. Permanecem disponíveis para os consumidores atuais. A decisão de contato em uma cena de física pertence ao motor.

## Limitação conhecida da biblioteca de geometria

Há uma divergência reproduzível na [geometria 3D](../../crates/resolve/src/std_math_geometry.tn). Um ponto calculado com `ray.at(t)` pode ficar fora da trajetória segundo as consultas do próprio raio. O risco é perder contatos na seleção de objetos pequenos ou distantes. O [teste de esfera](../../tests/vectors/geometry_sphere.tn) já cobre tangência alinhada a um eixo e um raio distante que passa fora da esfera. Faltam direções oblíquas e a ida e volta entre as consultas.

```tn
import std.math;

function main(): void {
    let ray = try math.Ray.new(vec3(0.0), vec3(1.0, 2.0, 3.0)) else { return; };
    let p = ray.at(304.0);
    let ball = try math.Sphere.new(p, 0.00001) else { return; };
    println(ball.contains(p));
    println(ray.distance_to(p));
    println(ball.intersect_ray(ray) ?? -1.0);
}
```

Em Windows x64 com LLVM, o primeiro caso perdido para essa esfera foi `t = 304`. O ponto pertence à esfera, a distância ao raio foi aproximadamente `3,73762e-5` e a interseção retornou `none`. O programa imprime `-1` para representar a ausência de contato.

Com origem zero, direção inicial `(1, 2, 3)` e `t` inteiro de 1 a 1.024, a tabela conta retornos `none` para alvos centrados em `ray.at(t)`. Os resultados se repetiram com GC e sem GC em `-O0` e `-O2`.

| Alvo | Precisão | Sem contato em 1.024 consultas |
| --- | --- | ---: |
| Esfera com raio zero | `f32` | 370 |
| Caixa com os dois cantos no ponto | `f32` | 195 |
| Esfera com raio 0,00001 | `f32` | 249 |
| Esfera com raio zero | `f64` | 336 |
| Caixa com os dois cantos no ponto | `f64` | 178 |

Este ensaio força casos no limite da precisão. As contagens não estimam a frequência de falhas em jogos. O arredondamento de `at(t)` pode deslocar o ponto da reta matemática. A projeção em `closest_point`, a distância por produto vetorial da esfera e as divisões por eixo da caixa arredondam de formas diferentes.

Se houver uma correção, testar casos de contato e de separação nas duas precisões antes de mudar a tolerância. Uma margem absoluta global poderia introduzir falsos positivos. Preservar a unidade do raio e o contrato de primeiro contato. A evidência acima é específica destas consultas e não caracteriza uma falha do backend.

---

## Histórico de entregas e recursos disponíveis

- [Tipos e operações](../plans/phase-30-vectors-matrices.md) incluem `vec<T,N>`, `mat<T,R,C>`, `vec2/3/4`, `mat2/3/4`, `simd` e máscaras. Os vetores aceitam leitura por índice e seleção de componentes como `v.zyx` e `v.rgb`. A igualdade de vetores retorna um único booleano.
- `v * v` multiplica componente a componente. `dot` calcula o produto escalar, `cross` o vetorial em 3D. Há `length`, `length_squared`, `normalize` e [funções por componente](../../tests/vectors/math_componentwise.tn), entre elas `abs`, `sqrt`, `min`, `max` e `clamp`.
- [Matrizes](../../tests/vectors/matrices.tn) aceitam construção por colunas ou diagonal escalar, `m * v`, `m * m`, `transpose`, escala e divisão por escalar. `mat4(1.0)` já cria a identidade. No teste, multiplicar pela base `(0,1,0)` devolveu a segunda coluna.
- [std.math](../../crates/resolve/src/std_math.tn) inclui `hypot`, `lerp`, `fma`, `approx_equal`, `fract`, conversão de ângulos, trigonometria, aritmética inteira segura, modular, saturada e operações de bits. A presença de uma função escalar não garante uma sobrecarga vetorial.

## Correções entregues na revisão 9 da Fase 30

O backend LLVM agora aceita `v += v`, `v *= v`, `m *= m`, `-m` e escalares em atribuições compostas. O produto de matrizes usa a mesma regra da expressão binária. Componentes, índices e swizzles podem receber valores. Uma troca como `v.xy = v.yx` captura as fontes antes da escrita. Destinos repetidos, inclusive `v.xr`, produzem E3004. Escritas através de vetores `read` produzem E1001.

`length` e `normalize` dividem pelo maior módulo antes de elevar ao quadrado. Para uma entrada finita não nula, a normalização dispensa reconstruir o comprimento original, que pode exceder o limite do tipo. `normalize_or_zero` retorna um vetor de zeros para entrada nula ou não finita. A fórmula de `length_squared` permanece inalterada.

### Diagnóstico original antes da revisão 9

| Prioridade | Problema anterior | Correção planejada no levantamento |
| --- | --- | --- |
| 1 | `v += v`, `v *= v`, `m *= m` e `-m` passam em `tn check`, mas o build LLVM falha com E0803 em `-O2`. | Comparar a [conversão para HIR](../../crates/hir/src/lower.rs) das formas simples e compostas. Reutilizar a operação tipada, avaliar o destino uma única vez e testar a saída nos dois backends. |
| 2 | `length` e `normalize` perdem resultados representáveis em `f32`, conforme tabela abaixo. | Escalonar pelos módulos máximos antes de elevar ao quadrado. Normalizar na escala reduzida. Tratar zero e não finitos explicitamente. Acrescentar `try_normalize` ou `normalize_or_zero`. |
| 3 | `v.x = 4.0`, `v[0] = 4.0` e `v.xy = v.yx` dão E9002 mesmo com `let write`. `v *= 2.0`, `v /= 2.0` e `m *= 2.0` dão E0301. | Suportar escrita em destino mutável e escala composta. Ler todo o lado direito antes de escrever, rejeitar destinos repetidos como `v.xx` e preservar a verificação de limites. |

A escrita em componentes segue o precedente de [máscaras de escrita do HLSL](https://learn.microsoft.com/en-us/windows/win32/direct3dhlsl/dx-graphics-hlsl-per-component-math). Para vetores degenerados, [glam Vec3](https://docs.rs/glam/latest/glam/f32/struct.Vec3.html) oferece variantes de normalização com falha explícita ou valor alternativo.

### Reprodução mínima

Para reproduzir no compilador anterior, usar uma expressão por vez com `tn check caso.tn` e `tn build caso.tn --no-gc -O2`. Para as variantes de matriz, imprimir `(m * v).x` ou `((-m) * v).x` para consumir o resultado. A forma explícita `m = m * m` compilou no mesmo ambiente.

```tn
function main(): void {
    let write v = vec3(1.0, 2.0, 3.0);
    let write m = mat3(vec3(1.0, 2.0, 0.0), vec3(0.0, 1.0, 0.0), vec3(0.0, 0.0, 1.0));
    v += v;
    println(v.y);
}
```

Resultados anteriores de `length(v)` e `normalize(v).x` em LLVM, Windows x64, `--no-gc`, tanto em `-O0` quanto em `-O2`.

| Entrada | Comprimento observado | Componente x observada | Resultado esperado |
| --- | --- | --- | --- |
| `vec3(3.0e30, 4.0e30, 0.0)` | infinito | 0 | aproximadamente 5e30 e 0,6 |
| `vec3(3.0e-30, 4.0e-30, 0.0)` | 0 | infinito | aproximadamente 5e-30 e 0,6 |
| `vec3(0.0)` | 0 | NaN | definir política explícita na variante segura |

O controle `length(vec3(3.0, 4.0, 0.0))` devolveu 5. A raiz de `dot(v,v)` perde informação no produto intermediário. O próprio `length_squared` pode legitimamente exceder a faixa de `f32`. Evitar mudar seu contrato.

## Convenções gráficas para o P1

A representação interna continua por colunas, com vetores-coluna e `clip = P * V * M * posição`. Separar o armazenamento no buffer da ordem algébrica. Para shaders que usam vetores-linha, adaptar a multiplicação e o envio da matriz na fronteira. Validar alinhamento e stride com uma matriz não simétrica e com `vec3`.

| Perfil inicial | Câmera | Z em NDC | Orientação vertical |
| --- | --- | --- | --- |
| Direct3D | LH, frente +Z | [0, 1] | viewport usual com origem superior |
| Vulkan | RH, frente -Z | [0, 1] | inverter Y uma vez, na projeção ou na viewport |
| OpenGL | RH, frente -Z | [-1, 1] | origem inferior por padrão |

Os perfis são configuráveis. A API gráfica não fixa a orientação da câmera. Usar enums independentes para `Handedness`, `DepthRange`, `DepthMode` e correção vertical. Compartilhar a orientação entre vista e projeção. Evitar booleanos posicionais.

- Em `look_at`, `z = normalize(target - eye)` em [LH](https://learn.microsoft.com/en-us/windows/win32/api/directxmath/nf-directxmath-xmmatrixlookatlh) e `z = normalize(eye - target)` em [RH](https://learn.microsoft.com/en-us/windows/win32/api/directxmath/nf-directxmath-xmmatrixlookatrh). Calcular `x = normalize(cross(up,z))` e `y = cross(z,x)`. Usar os eixos nas linhas da vista e `-dot(eixo,eye)` na translação. Rejeitar alvo coincidente e up colinear.
- Em perspectiva e ortográfica, escolher [intervalo de profundidade](https://docs.vulkan.org/guide/latest/depth.html) e sentido de Z independentemente. Reverse-Z troca os extremos e exige comparação e limpeza coerentes. Permitir plano distante infinito em perspectiva. Documentar FOV vertical em radianos.
- No Vulkan, a [viewport com altura negativa](https://docs.vulkan.org/refpages/latest/refpages/source/VkViewport.html) já corrige Y. Conferir winding e culling. Aplicar a mesma convenção em `project` e `unproject`.
- Testar LH e RH contra os dois intervalos, Z normal e reverso. Verificar olho na origem, sinal do Z do alvo, near/far após divisão por W, orientação dos cantos, ida e volta mundo/tela e transposição na interoperabilidade.

## P1 — construção, acesso e movimento entregues

- [Construção](../../tests/vectors/composition.tn) permite `vec4(position, 1.0)`, argumentos mistos e colunas em matrizes retangulares. Cada argumento é avaliado uma vez.
- [Acesso](../../tests/vectors/matrix_access.tn) inclui `m[c]`, `m[c][r]`, `m.col(c)` e `m.row(r)`. Os índices permitem escrita e os métodos devolvem valores. A ordem lógica é a mesma em campos `row_major`.
- [Movimento](../../tests/vectors/movement.tn) inclui `math.distance_squared`, `math.distance`, `math.direction_to`, `math.limit_length` e `math.move_toward` em 2D, 3D e 4D, com `f32` e `f64`. Os [ângulos](../../tests/vectors/movement_angles.tn) `math.angle_to` e `math.signed_angle_to` são dados em radianos para 2D e 3D. Em 3D o sinal depende do eixo escolhido pelo chamador. Veja o [manual](../../manual/09-stdlib.md#vector-movement).

## P1 — sobrecargas e superfícies entregues

- [Interpolação e comparação](../../tests/vectors/vector_interpolation.tn) aceitam vetores de 2 a 4 componentes em `f32` e `f64`. O peso pode ser escalar ou vetorial. A comparação retorna um único booleano e aceita `Tolerance`.
- [FMA](../../tests/vectors/vector_fma.tn) mantém o arredondamento único em cada componente. [Clamp](../../tests/vectors/vector_clamp.tn) aceita limites escalares e vetoriais independentes, inclusive em SIMD.
- [Projeção, deslizamento e reflexão](../../tests/vectors/surface_response.tn) aceitam eixos e normais não unitários. A [refração](../../tests/vectors/surface_refraction.tn) devolve uma direção unitária ou zero em caso de reflexão interna total. Veja o [manual](../../manual/09-stdlib.md#vector-interpolation-and-surfaces).

## P1 — operações de matrizes entregues

- [Determinante](../../tests/vectors/matrix_determinant.tn), [inversa geral](../../tests/vectors/matrix_inverse.tn) e [ortonormalização](../../tests/vectors/matrix_orthonormalize.tn) aceitam matrizes quadradas de ordem 2 a 4 em `f32` e `f64`.
- [Inversa afim](../../tests/vectors/matrix_affine_inverse.tn) separa translação e parte linear em coordenadas homogêneas 2D e 3D. As inversões e a ortonormalização retornam `none` em caso de degeneração. Veja o [manual](../../manual/09-stdlib.md#square-matrices).

## P1 — transformação de normais, pontos e direções entregue

- [Normais](../../tests/vectors/transform_normal.tn) usam a inversa transposta da parte linear. A operação preserva a perpendicularidade mesmo com cisalhamento e escala não uniforme e retorna `none` para uma parte linear singular.
- [Pontos](../../tests/vectors/transform_point.tn) incluem a translação e [direções](../../tests/vectors/transform_direction.tn) usam apenas a parte linear. O [manual](../../manual/09-stdlib.md#transforming-points-directions-and-normals) mostra a distinção entre uma matriz 3×3 linear 3D e uma afim 2D.

## P1 — rotações com quaternions entregues

- [Quat e Quat64](../../tests/vectors/quat_rotation.tn) representam rotações unitárias em 3D. Aceitam eixo e ângulo em radianos, duas direções ou componentes em ordem xyzw. Incluem identidade, conjugado, inversa, normalização, rotação de vetor e conversão para matriz 3×3.
- [Composição](../../tests/vectors/quat_compose.tn) aplica `a.then(b)` na ordem de leitura. A [interpolação esférica](../../tests/vectors/quat_slerp.tn) segue o arco curto. Veja o [manual](../../manual/09-stdlib.md#quaternion-rotations).

## P1 — composição e decomposição TRS entregues

- [Composição](../../tests/vectors/trs_compose.tn) em 2D e 3D com `f32` e `f64`. A ordem `T * R * S` aplica primeiro a escala local, depois a rotação e por último a translação.
- [Decomposição](../../tests/vectors/trs_decompose.tn) com reflexão em X e [rejeição](../../tests/vectors/trs_invalid.tn) de perspectiva, cisalhamento e eixos degenerados. Em [hierarquias](../../tests/vectors/trs_hierarchy.tn), manter a matriz completa se o produto introduzir cisalhamento. Veja o [manual](../../manual/09-stdlib.md#translation-rotation-and-scale).

## P1 — câmera e projeções entregues

- [Vista](../../tests/vectors/camera_look_at.tn), [perspectiva](../../tests/vectors/camera_perspective.tn) e [ortográfica](../../tests/vectors/camera_orthographic.tn) compartilham a configuração de câmera. Os perfis DirectX, Vulkan e OpenGL admitem ajustes independentes de orientação, intervalo de profundidade, Z reverso e inversão vertical.
- [Projeção](../../tests/vectors/camera_project.tn) e [desprojeção](../../tests/vectors/camera_unproject.tn) usam a mesma matriz e viewport. O [teste de integração](../../tests/vectors/camera_conventions.tn) inclui modelo, vista, projeção e armazenamento por linhas. Veja o [manual](../../manual/09-stdlib.md#camera-and-projection).

## P1 — sobrecargas vetoriais concluídas

- [Conversão para graus](../../tests/vectors/vector_degrees.tn) complementa a conversão para radianos em vetores de 2 a 4 componentes. A [comparação de matrizes](../../tests/vectors/matrix_approx_equal.tn) aceita matrizes quadradas e retangulares de 2 a 4 linhas e colunas, com tolerância padrão ou `Tolerance` explícita. Veja o [manual](../../manual/09-stdlib.md#comparing-matrices).

- [Parte fracionária](../../tests/vectors/vector_fract.tn) e [conversão para radianos](../../tests/vectors/vector_radians.tn) aceitam vetores de 2 a 4 componentes em ambas as precisões. A parte fracionária preserva o sinal do valor de entrada.
- [Mínimo](../../tests/vectors/vector_min.tn) e [máximo](../../tests/vectors/vector_max.tn) aceitam um escalar à esquerda ou à direita de um vetor numérico ou SIMD. O [manual](../../manual/09-stdlib.md#vector-interpolation-and-surfaces) inclui exemplos.

## P2 — limites, transições e conversão de intervalos entregues

- [Saturação](../../tests/vectors/vector_saturate.tn) limita o valor a [0, 1]. A [função degrau](../../tests/vectors/vector_step.tn) inclui o limiar e a [transição cúbica](../../tests/vectors/vector_smoothstep.tn) admite intervalos decrescentes.
- [Posição no intervalo](../../tests/vectors/vector_inverse_lerp.tn) e [conversão entre intervalos](../../tests/vectors/vector_remap.tn) permitem extrapolação. O [manual](../../manual/09-stdlib.md#thresholds-and-range-conversion) descreve o tratamento de intervalos degenerados e os formatos vetoriais.

## P2 — normais e curvas de animação entregues

- [Raiz quadrada recíproca](../../tests/vectors/vector_rsqrt.tn) usa a raiz nativa. [Orientação da normal](../../tests/vectors/vector_faceforward.tn) aceita uma referência opcional e preserva a magnitude.
- [Transição quíntica](../../tests/vectors/vector_smootherstep.tn) e [temporização](../../tests/vectors/vector_ease.tn) cobrem 11 famílias de curvas com três modos.
- [Bézier quadrática](../../tests/vectors/vector_quadratic_bezier.tn), [Bézier cúbica](../../tests/vectors/vector_cubic_bezier.tn), [Hermite](../../tests/vectors/vector_hermite.tn) e [Catmull–Rom uniforme](../../tests/vectors/vector_catmull_rom.tn) aceitam um parâmetro comum ou um por componente. Veja o [manual](../../manual/09-stdlib.md#reciprocal-roots-oriented-normals-and-animation-curves).

## P2 — geometria 3D entregue

- [Raio](../../tests/vectors/geometry_ray.tn) com direção unitária e [plano](../../tests/vectors/geometry_plane.tn) com distância orientada. O primeiro contato à frente da origem é medido em unidades da cena.
- [Caixa alinhada aos eixos](../../tests/vectors/geometry_aabb.tn), [esfera](../../tests/vectors/geometry_sphere.tn) e [frustum](../../tests/vectors/geometry_frustum.tn) admitem consulta de ponto mais próximo, distância e contenção. As [interseções](../../tests/vectors/geometry_overlap.tn) incluem tangências e [contenção entre volumes](../../tests/vectors/geometry_volumes.tn).
- [Câmeras](../../tests/vectors/geometry_camera.tn) incluem os três perfis, profundidade reversa e perspectiva infinita. O [manual](../../manual/09-stdlib.md#3d-intersections-and-closest-points) mostra a API nas duas precisões.
