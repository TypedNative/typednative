# Phase 30 — Native Vectors & Matrices — estado de implementação
> Spec: [`phase-30-vectors-matrices.md`](../plans/phase-30-vectors-matrices.md) · Revision 13 (frozen) · Auditoria: [`docs/audit/phase-30.md`](../audit/phase-30.md) (2026-10-11)

## 1. Estado

Classe (do banner): **Done**.

### Revisão 13 — Ergonomia de matemática e construtores

As 19 primitivas de matemática escalar, vetorial e matricial também são exportadas por identidade em `std.math`. As oito operações restritas a ponto flutuante validam o argumento após a inferência. Os construtores de vetores e matrizes compartilham as regras e a geração de código entre formas curtas e explícitas.

O [manual de tipos](../../manual/02-types.md) documenta o preenchimento e a diagonal. O [manual da biblioteca](../../manual/09-stdlib.md#mathematics) mostra os nomes qualificados. A [revisão de ergonomia](math-ergonomics.md) registra os testes e as decisões.

Validação em 17/12/2026 no Windows x64 com LLVM. Foram 240 casos de `tests/vectors`, 29 de `tests/layers/math*.tn` e 19 de `tests/overload`. Cada configuração verificou 138 saídas esperadas, 137 rejeições pelo compilador e 13 falhas esperadas em execução.

| Configuração | Com GC | Sem GC |
| --- | --- | --- |
| `-O0` | 288/288 | 288/288 |
| `-O2` | 288/288 | 288/288 |

O Windows negou a criação de um arquivo de bloqueio em `math_constants.tn` com `-O2 --no-gc`. A repetição com um nome de saída exclusivo passou. Os 21 testes de geração de código, os 31 testes de conclusão e diagnóstico e os 384 testes unitários de `ty`, `hir`, `resolve` e `codegen-llvm` passaram. Também passaram `cargo check --workspace --all-targets` e o verificador de status.

A validação global ainda encontra diferenças de formatação e avisos do Clippy em código preexistente de `analyses`, `codegen-c` e `codegen-llvm`. O Clippy estrito com `--no-deps` passou em `resolve`, `ty`, `hir` e `analysis`. A suíte completa do workspace ficou fora desta rodada para limitar gravações no SSD.

<a id="math-parity"></a>
### Conversão vetorial para graus e comparação de matrizes

O [manual](../../manual/09-stdlib.md#comparing-matrices) mostra as duas operações. A conversão para graus chama a implementação escalar por componente. As matrizes usam a comparação vetorial de cada coluna lógica, com curto-circuito na primeira diferença. A mesma tolerância vale para todos os elementos.

```yaml
spec_ref: "Fase 30 rev 12, frozen. Extensão de std.math em 17/12/2026."
files_changed:
  - path: crates/resolve/src/std_math.tn
    why: "Manter as implementações escalares de degrees no conjunto de sobrecargas gerado."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar seis variantes vetoriais de degrees e 36 variantes matriciais de approx_equal."
  - path: tests/vectors/vector_degrees*
    why: "Cobrir larguras, precisões, valores especiais, ida e volta e avaliação única."
  - path: tests/vectors/matrix_approx_equal*
    why: "Cobrir matrizes retangulares, armazenamento por linhas, tolerâncias e erros de tipo."
  - path: manual/09-stdlib.md
    why: "Exemplificar conversão e comparação com tolerância opcional."
  - path: docs/status/math-backlog.md
    why: "Atualizar a cobertura de conversões e comparações."
  - path: docs/status/math-games-3d.md
    why: "Registrar as duas entregas do P1."
  - path: docs/status/phase-30.md
    why: "Registrar escopo e validação."
invariants_preserved: ["f32 e f64", "dimensões de 2 a 4", "regras escalares de Tolerance", "sem alteração de operadores"]
spec_gaps_found: []
tests_added: [vector_degrees, vector_degrees_type, vector_degrees_shape, matrix_approx_equal, matrix_approx_equal_shape, matrix_approx_equal_type, matrix_approx_equal_limits]
commands_run:
  - cmd: "tn build e tn check no Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "225 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 1092 verificações. Um bloqueio de arquivo no Windows exigiu repetir geometry_plane em -O0 e geometry_volumes em -O2 com outro nome de saída em ambos os modos de GC."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "225 e 19 aprovados."
  - cmd: "tn build -O2 --no-gc e referência Python com semente 30127"
    result: pass
    note: "Exemplo do manual e 402 verificações contra math.degrees e math.isclose. Seis vetores e 396 comparações de matrizes, variando cada elemento nas 18 combinações de dimensões e precisão com limites padrão e explícitos."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 aprovados."
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math simd overload"
    result: pass
    note: "21 aprovados."
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Execução verificada em Windows x64 com LLVM."]
```

<a id="geometry"></a>
### Extensão de biblioteca — geometria 3D

O [manual](../../manual/09-stdlib.md#3d-intersections-and-closest-points) descreve as consultas nas duas precisões. O frustum utiliza as desigualdades homogêneas da matriz de projeção e vista e o limite inferior de profundidade da câmera. A projeção no interior de uma face resolve o caso simples. Os demais candidatos ficam nas retas de interseção de pares de planos, recortadas pelas faces restantes. Isso inclui vértices e arestas sem limite distante.

```yaml
spec_ref: "Fase 30 rev 12, frozen. Extensão de std.math em 16/12/2026."
files_changed:
  - path: crates/resolve/src/std_math_geometry.tn
    why: "Definir Ray, Plane, Aabb, Sphere e Frustum, interseções e consultas de proximidade."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Incluir o módulo nas duas precisões."
  - path: tests/vectors/geometry_*
    why: "Cobrir contatos, separação, degeneração, convenções gráficas e incompatibilidade de tipos."
  - path: manual/09-stdlib.md
    why: "Mostrar construção, distâncias e direções de consulta."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o P2."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e validação."
invariants_preserved: ["f32 e f64", "vetores coluna", "projeção * vista", "perfis de câmera independentes"]
spec_gaps_found:
  - description: "O P2 não definia as convenções de contato ou o parâmetro do raio."
    marker: "SPEC-GAP: docs/status/phase-30.md#geometry"
    resolution_chosen: "A direção é unitária. A distância de entrada é não negativa. A origem interna dá zero, assim como um raio coplanar. Os sólidos incluem a fronteira."
  - description: "Formas degeneradas e projeção infinita."
    marker: "SPEC-GAP: docs/status/phase-30.md#geometry"
    resolution_chosen: "Caixas planas e esferas de raio zero são válidas. Direção ou normal nula e matriz singular dão none. A desigualdade constante positiva da projeção infinita é redundante."
tests_added: [geometry_ray, geometry_plane, geometry_aabb, geometry_sphere, geometry_frustum, geometry_camera, geometry_overlap, geometry_volumes, geometry_ray_shape, geometry_precision, geometry_frustum_shape]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "218 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 1064 verificações."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "218 e 19 aprovados."
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3051"
    result: pass
    note: "Exemplo do manual e 216 casos f64. Projeções com campo vertical de 90 graus, aspecto 1,5, três perfis, Z normal e reverso e distância máxima 8 ou infinita. Bisseção da derivada da distância quadrática nas seções retangulares para conferir ponto e distância com tolerância 1e-10. Testes de esfera e caixa em cada caso."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 aprovados."
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math simd overload"
    result: pass
    note: "21 aprovados."
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Execução em Windows x64 com LLVM. Testes próximos da tangência dependem da precisão. Usar coordenadas finitas com intermediários representáveis e preferir as variantes 64 em cenas com grande variação de escala."]
```

<a id="splines"></a>
### Extensão de biblioteca — normais e curvas de animação

O [manual](../../manual/09-stdlib.md#reciprocal-roots-oriented-normals-and-animation-curves) mostra como combinar tempo e posição. Bézier usa o algoritmo de De Casteljau com o mesmo `lerp` de `std.math`. Catmull–Rom calcula as tangentes centrais e reutiliza Hermite.

```yaml
spec_ref: "Fase 30 rev 12, frozen. Extensão de std.math em 16/12/2026."
files_changed:
  - path: crates/resolve/src/std_math.tn
    why: "Definir Easing e EaseMode."
  - path: crates/resolve/src/std_math_curves.tn
    why: "Calcular a raiz recíproca e curvas para ambas as precisões."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar sobrecargas vetoriais e orientar a normal com um único produto escalar."
  - path: tests/vectors/vector_*
    why: "Cobrir oito operações, casos extremos e rejeição de tipos incompatíveis."
  - path: manual/09-stdlib.md
    why: "Mostrar interpolação de posição, tangentes e domínio do parâmetro."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o P2."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e validação."
invariants_preserved: ["mesma dimensão e precisão por curva", "normais sem mudança de magnitude", "parâmetro escalar ou por componente", "sem alteração de operadores nativos"]
spec_gaps_found:
  - description: "O P2 não especificava as curvas adicionais nem o domínio do parâmetro."
    marker: "SPEC-GAP: docs/status/phase-30.md#splines"
    resolution_chosen: "smootherstep segue smoothstep. Bézier, Hermite e Catmull–Rom uniforme extrapolam. ease limita o tempo, com 11 curvas em três modos. Back e Elastic permitem ultrapassar os extremos."
  - description: "Tratamento de zeros, referência e tangência."
    marker: "SPEC-GAP: docs/status/phase-30.md#splines"
    resolution_chosen: "rsqrt calcula 1 / sqrt(x). faceforward usa a própria normal por padrão e a inverte quando o produto escalar é zero."
tests_added: [vector_rsqrt, vector_rsqrt_type, vector_faceforward, vector_faceforward_type, vector_smootherstep, vector_smootherstep_type, vector_quadratic_bezier, vector_quadratic_bezier_type, vector_cubic_bezier, vector_cubic_bezier_type, vector_hermite, vector_hermite_type, vector_catmull_rom, vector_catmull_rom_type, vector_ease, vector_ease_type]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "207 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 1020 verificações."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "207 e 19 aprovados."
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 30126"
    result: pass
    note: "Exemplo do manual e 1188 componentes em 396 chamadas. Tolerâncias absolutas de 3e-5 em f32 e 1e-12 em f64. Todos os modos de ease nas três larguras."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 aprovados."
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math simd overload"
    result: pass
    note: "21 aprovados."
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Execução em Windows x64 com LLVM. O sinal de faceforward depende da precisão do produto escalar. Usar vetores finitos com produto representável."]
```

<a id="curves"></a>
### Extensão de biblioteca — limites e conversão de intervalos

As cinco operações do [manual](../../manual/09-stdlib.md#thresholds-and-range-conversion) usam a implementação escalar por componente. `inverse_lerp` escala as diferenças quando a subtração transborda, preservando intervalos pequenos no caminho comum. `remap` reutiliza `inverse_lerp` e `lerp`.

```yaml
spec_ref: "Fase 30 rev 12, frozen. Extensão de std.math em 16/12/2026."
files_changed:
  - path: crates/resolve/src/std_math_curves.tn
    why: "Implementar os cálculos em uma fonte comum às duas precisões."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar as variantes escalares e vetoriais, incluindo a assinatura de cinco parâmetros."
  - path: tests/vectors/vector_*
    why: "Cobrir as cinco operações com exemplos numéricos, limites e rejeição de tipos incompatíveis."
  - path: manual/09-stdlib.md
    why: "Exemplificar a ordem dos argumentos e explicar o tratamento de intervalos degenerados."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o P2."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e validação."
invariants_preserved: ["sem alteração dos operadores nativos", "f32 e f64", "mesma dimensão e precisão por chamada", "extremos exatos de lerp"]
spec_gaps_found:
  - description: "A fase não especifica a convenção de limiares e intervalos degenerados."
    marker: "SPEC-GAP: docs/status/phase-30.md#curves"
    resolution_chosen: "step inclui a igualdade. smoothstep com extremos finitos iguais vira step. inverse_lerp e remap extrapolam e retornam NaN se a origem tiver largura zero. NaN se propaga por componente."
  - description: "Ordem e combinações dos argumentos de remap."
    marker: "SPEC-GAP: docs/status/phase-30.md#curves"
    resolution_chosen: "Valor, par de origem e par de destino, cada um escalar ou vetorial. Cada par tem um único tipo."
tests_added: [vector_saturate, vector_saturate_type, vector_step, vector_step_type, vector_smoothstep, vector_smoothstep_type, vector_inverse_lerp, vector_inverse_lerp_type, vector_remap, vector_remap_type]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "191 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 956 verificações."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "191 e 19 aprovados."
  - cmd: "tn build -O2 --no-gc e referência independente em Python com frações exatas e semente 30125"
    result: pass
    note: "Exemplo do manual e 450 componentes em 150 chamadas. Todas as combinações suportadas de tipos e larguras vetoriais."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 aprovados."
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math simd overload"
    result: pass
    note: "21 aprovados."
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Execução em Windows x64 com LLVM. A extrapolação usa a precisão do tipo escolhido e pode exceder o intervalo representável."]
```

### Revisão 12 — mínimo e máximo mistos, parte fracionária e radianos

O [manual](../../manual/09-stdlib.md#vector-interpolation-and-surfaces) mostra a forma escalar e a vetorial. `math.fract` e `math.radians` usam a função escalar por componente em `vec` de 2 a 4 elementos `f32` ou `f64`. O prelúdio aceita um escalar de mesmo tipo que o elemento em qualquer lado de `min` e `max`, para todas as larguras numéricas suportadas de `vec` e `simd`.

```yaml
spec_ref: "Fase 30 rev 12, frozen. Seção de funções por componente e extensão de std.math em 16/12/2026"
files_changed:
  - path: crates/resolve/src/std_math.tn
    why: "Manter implementações escalares e mover os conjuntos de sobrecargas para o gerador."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar as seis variantes vetoriais de cada função junto com as duas escalares."
  - path: crates/ty/src/check/simd.rs
    why: "Validar os dois operandos de min e max, incluindo o escalar à esquerda."
  - path: crates/hir/src/lower.rs
    why: "Reusar o temporário escalar em todas as componentes."
  - path: tests/vectors/vector_*
    why: "Validar resultados, ordem de avaliação, tipos incompatíveis e formas incompatíveis."
  - path: manual/09-stdlib.md
    why: "Documentar as chamadas e os tipos suportados."
  - path: docs/plans/phase-30-vectors-matrices.md
    why: "Resolver a questão de operandos mistos na revisão 12."
  - path: docs/plans/CHANGELOG.md
    why: "Registrar a revisão."
  - path: docs/plans/README.md
    why: "Atualizar o índice."
  - path: docs/IMPLEMENTATION_PLAN.md
    why: "Atualizar a revisão da fase."
  - path: docs/status/math-games-3d.md
    why: "Encerrar as sobrecargas pendentes do P1."
  - path: docs/status/phase-30.md
    why: "Registrar a validação."
invariants_preserved: ["argumentos avaliados uma vez em ordem de escrita", "tipo e largura do vetor", "semântica escalar de NaN e zero com sinal"]
spec_gaps_found: []
tests_added: [vector_fract, vector_fract_type, vector_radians, vector_radians_shape, vector_min, vector_min_kind, vector_min_shape, vector_min_type, vector_max, vector_max_kind, vector_max_shape, vector_max_type]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "181 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 916 verificações."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "181 e 19 aprovados."
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3012"
    result: pass
    note: "Exemplo do manual e 188 comparações, incluindo 60 de floats e 128 de inteiros com e sem sinal."
  - cmd: "tn build -O2 --no-gc, microbenchmark local sem baseline registrado"
    result: pass
    note: "5 milhões de iterações de max(min(high, v + passo), low) em ivec4. Mediana de 21 execuções alternadas após 3 aquecimentos por variante. Escalares em 20,541 ms e construção explícita de ivec4 em 20,553 ms. Seções .text idênticas byte por byte (257536 bytes)."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p ty -p hir -p resolve --lib"
    result: pass
    note: "368 aprovados."
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math simd overload"
    result: pass
    note: "21 aprovados."
  - cmd: "cargo clippy -p ty -p hir -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem diagnósticos nos três pacotes."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos. rustfmt passou em math.rs e simd.rs."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Execução em Windows x64 com LLVM. A medição local de tempo depende da carga da máquina."]
```

### Extensão de biblioteca — câmera e projeções

O [manual](../../manual/09-stdlib.md#camera-and-projection) detalha as convenções, a escolha de viewport, o uso de Z reverso e os parâmetros de projeção em ambas as precisões. O [plano](math-games-3d.md#convenções-gráficas-para-o-p1) registra as combinações das convenções gráficas.

```yaml
spec_ref: "Fase 30 rev 11, frozen. Extensão de std.math em 16/12/2026"
files_changed:
  - path: crates/resolve/src/std_math_camera.tn
    why: "Definir perfis e opções independentes por enum."
  - path: crates/resolve/src/std_math_projection.tn
    why: "Calcular vista, projeções e conversões de coordenadas."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar as duas precisões e as cinco famílias de sobrecargas."
  - path: tests/vectors/camera_*
    why: "Validar eixos, planos, orientação vertical, profundidade, ida e volta e erros."
  - path: manual/09-stdlib.md
    why: "Mostrar os perfis e a integração com a viewport."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o plano de operações gráficas."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e validação."
invariants_preserved: ["vetores-coluna", "projeção * vista * modelo", "ângulos em radianos"]
spec_gaps_found:
  - description: "Valores iniciais de projeção, recorte e divisão homogênea."
    marker: "SPEC-GAP: docs/status/phase-30.md#spec_gaps_found"
    resolution_chosen: "Configuração compartilhada de câmera. W positivo e coordenadas contínuas sem saturação."
tests_added: [camera_look_at, camera_look_at_shape, camera_perspective, camera_orthographic, camera_projection_type, camera_project, camera_viewport_type, camera_unproject, camera_unproject_shape, camera_conventions]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "169 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 868 verificações. simd_int_div_zero_lane_traps em -O0 --no-gc passou após repetir com outro executável por bloqueio de arquivo no Windows."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "169 passed, 0 failed / 19 passed, 0 failed"
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3016"
    result: pass
    note: "Exemplo do manual e 384 comparações em 96 casos. Duas orientações, dois intervalos de Z, dois sentidos, três opções de Y, duas precisões e dois pontos por combinação."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 passed, 0 failed"
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math overload"
    result: pass
    note: "12 passed, 0 failed"
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Validação numérica em CPU no Windows x64 com LLVM. Sem execução em GPU."]
```

### Extensão de biblioteca — composição e decomposição TRS

O [manual](../../manual/09-stdlib.md#translation-rotation-and-scale) mostra `compose_trs`, `decompose_trs` e os tipos com campos editáveis. A composição escala diretamente as colunas da rotação. A decomposição mede cada eixo independentemente, valida ortogonalidade e recupera o quaternion por uma componente bem condicionada, inclusive em meias-voltas.

```yaml
spec_ref: "Fase 30 rev 11, frozen. Extensão de std.math em 16/12/2026"
files_changed:
  - path: crates/resolve/src/std_math_trs.tn
    why: "Compor e decompor transformações afins sem cisalhamento em 2D e 3D."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Compartilhar a implementação entre precisões e registrar as sobrecargas."
  - path: tests/vectors/trs_*
    why: "Validar ordem, reflexão, precisão, hierarquias, casos degenerados e diagnósticos."
  - path: manual/09-stdlib.md
    why: "Mostrar o uso e explicar a ambiguidade dos sinais da escala."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o plano de transformações."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e validação."
invariants_preserved: ["vetores-coluna", "rotação ativa", "ângulos em radianos", "precisão dos operandos"]
spec_gaps_found:
  - description: "Sinais da escala e critério de cisalhamento."
    marker: "SPEC-GAP: docs/status/phase-30.md#spec_gaps_found"
    resolution_chosen: "Reflexão em X. Tolerância angular por produto escalar normalizado."
tests_added: [trs_compose, trs_compose_type, trs_decompose, trs_decompose_shape, trs_invalid, trs_hierarchy]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "159 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 828 verificações. global_array_init em -O0 --no-gc passou após repetir com outro executável por bloqueio de arquivo no Windows."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "159 passed, 0 failed / 19 passed, 0 failed"
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3015"
    result: pass
    note: "Exemplo do manual e 512 comparações em 128 casos. Matrizes 2D por seno e cosseno, 3D por Rodrigues, todas as combinações de sinais."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 passed, 0 failed"
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math overload"
    result: pass
    note: "12 passed, 0 failed"
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Validação de execução restrita ao Windows x64 com LLVM."]
```

### Extensão de biblioteca — rotações com quaternions

O [manual](../../manual/09-stdlib.md#quaternion-rotations) mostra o uso de `math.Quat` e `math.Quat64`. Em vetores-coluna, `a.then(b)` aplica as rotações na ordem de leitura e corresponde ao produto de Hamilton de b por a. A interpolação usa o arco curto, com interpolação linear normalizada quando o quadrado da distância entre as representações alinhadas é no máximo oito vezes o epsilon do tipo.

```yaml
spec_ref: "Fase 30 rev 11, frozen. Extensão de std.math em 16/12/2026"
files_changed:
  - path: crates/resolve/src/std_math_quat.tn
    why: "Implementar rotações unitárias, composição e interpolação esférica."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Compartilhar as fórmulas entre as duas precisões e registrar math.slerp."
  - path: tests/vectors/quat_*
    why: "Testar rotações e proteger as invariantes de tipo e construção."
  - path: manual/09-stdlib.md
    why: "Documentar convenções de rotação e limites da interpolação."
  - path: docs/status/math-games-3d.md
    why: "Atualizar o plano de transformações."
  - path: docs/status/phase-30.md
    why: "Registrar decisões e evidências."
invariants_preserved: ["vetores-coluna", "ângulos em radianos", "mesma precisão para todos os operandos"]
spec_gaps_found:
  - description: "Ordem de composição, representação, direções opostas e pesos fora do intervalo."
    marker: "SPEC-GAP: docs/status/phase-30.md#spec_gaps_found"
    resolution_chosen: "Quaternions unitários xyzw, composição em ordem de aplicação, eixo perpendicular determinístico, peso limitado a [0, 1] e NaN devolve a origem."
tests_added: [quat_rotation, quat_unchecked, quat_shape, quat_compose, quat_compose_type, quat_slerp, quat_slerp_type]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "153 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 804 verificações. mask_tuple_layout em -O0 --no-gc e row_major em -O2 com GC passaram após repetir com arquivos distintos por bloqueio de executável no Windows."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "153 passed, 0 failed / 19 passed, 0 failed"
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3014"
    result: pass
    note: "Exemplo do manual e 256 comparações em 64 casos. Fórmula de Rodrigues, rotação relativa por matriz e alinhamento entre direções."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 passed, 0 failed"
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math overload"
    result: pass
    note: "12 passed, 0 failed"
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Persistem diferenças em 41 arquivos fora do escopo."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Persistem diagnósticos em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["Validação de execução restrita ao Windows x64 com LLVM."]
```

### Extensão de biblioteca — normais, pontos e direções

O [manual](../../manual/09-stdlib.md#transforming-points-directions-and-normals) mostra as três operações em uma base com escala e cisalhamento. A matriz é o primeiro argumento. A largura do vetor distingue a aplicação linear 3D da transformação afim 2D quando a matriz é 3×3.

```yaml
spec_ref: "Fase 30 rev 11, frozen. Extensão de std.math em 16/12/2026"
files_changed:
  - path: crates/resolve/src/std_math_matrix.tn
    why: "Reusar a inversão com pivoteamento e aplicar a transposta por produtos escalares."
  - path: crates/resolve/src/stdlib/math.rs
    why: "Gerar as sobrecargas lineares e afins de f32 e f64."
  - path: tests/vectors/transform_*
    why: "Cobrir o resultado numérico e rejeitar tipos e dimensões incompatíveis."
  - path: manual/09-stdlib.md
    why: "Documentar a semântica e mostrar um exemplo completo."
  - path: docs/status/math-games-3d.md
    why: "Atualizar as pendências de transformações."
  - path: docs/status/phase-30.md
    why: "Registrar as decisões e a validação."
invariants_preserved: ["vetores-coluna", "matrizes por colunas", "precisão pública do argumento"]
spec_gaps_found:
  - description: "Normalização de normais, parte ativa e tratamento de projeções."
    marker: "SPEC-GAP: docs/status/phase-30.md#spec_gaps_found"
    resolution_chosen: "Aplicar a inversa transposta sem normalizar. Só o ponto recebe translação. Sem divisão por w."
tests_added: [transform_normal, transform_normal_shape, transform_point, transform_point_type, transform_direction, transform_direction_shape]
commands_run:
  - cmd: "tn build e tn check em Windows x64 com LLVM, GC e --no-gc, -O0 e -O2"
    result: pass
    note: "146 casos de vetores, 29 de matemática e 19 de sobrecarga por configuração. Total de 776 verificações. simd_convert em -O2 com GC passou após nova tentativa com outro executável por bloqueio de arquivo no Windows."
  - cmd: "tn test tests/vectors e tn test tests/overload"
    result: pass
    note: "146 passed, 0 failed / 19 passed, 0 failed"
  - cmd: "tn build -O2 --no-gc e referência independente em Python com semente 3013"
    result: pass
    note: "Exemplo do manual e 288 comparações em 96 casos. Inversa transposta por cofatores racionais."
  - cmd: "cargo build -p driver -p codegen-c e cargo check --workspace --all-targets"
    result: pass
    note: "Backend C congelado, apenas compilado."
  - cmd: "cargo test -p resolve --lib"
    result: pass
    note: "140 passed, 0 failed"
  - cmd: "cargo test -p driver --test codegen -- vector_math matrix_math explicit_vector_ctors row_major_matrix component_math overload"
    result: pass
    note: "12 passed, 0 failed"
  - cmd: "rustfmt --edition 2021 --check crates/resolve/src/stdlib/math.rs e cargo clippy -p resolve --all-targets --all-features -- -D warnings"
    result: pass
    note: "Sem erros no escopo alterado."
  - cmd: "cargo fmt --all -- --check"
    result: fail
    note: "Diferenças em 41 arquivos fora desta alteração, incluindo effect_contracts.rs e mir_access.rs."
  - cmd: "cargo clippy --workspace --all-targets --all-features -- -D warnings"
    result: fail
    note: "Diagnósticos fora da alteração em analyses, codegen-c e codegen-llvm."
  - cmd: "cargo test --workspace"
    result: skipped
    note: "Validação focada para limitar gravações no SSD."
metrics_exceeded: []
open_risks: ["As funções afins pressupõem a última linha homogênea e não validam matrizes de projeção."]
```

### Extensão de biblioteca — matrizes quadradas

O [manual](../../manual/09-stdlib.md#square-matrices) descreve as quatro operações de `std.math`. A extensão usa os tipos e operadores da revisão 11. As colunas da matriz de trabalho usam `f64`. A inversão usa Gauss-Jordan com pivoteamento por colunas. A ortonormalização usa Gram-Schmidt modificado com uma segunda passagem.

O [caso mínimo](../../tests/vectors/matrix_write_view_return.tn) expôs uma liberação dupla ao retornar uma cópia de matriz por uma referência `let write`. A análise de armazenamento agora mantém o endereço emprestado local e classifica o dono separadamente, conforme a Fase 11 §5.7.

#### Validação das operações de matrizes

Windows x64 com LLVM em 16/12/2026. Passaram os 140 casos de vetores, 29 de matemática e 19 de sobrecarga nas quatro combinações de GC e sem GC com `-O0` e `-O2`. Foram 752 verificações, com 92 saídas, 83 diagnósticos e 13 falhas de execução esperadas por configuração. Em `-O2` com GC, `align` passou em repetição isolada após o Windows negar a substituição do executável temporário na primeira tentativa.

Também passaram os 408 testes de biblioteca de `analyses`, 19 regressões selecionadas de `driver --test codegen`, `tn test tests/vectors` e `tn test tests/overload`. O backend C congelado foi compilado. Em `-O2 --no-gc`, o exemplo do manual e 240 verificações numéricas adicionais passaram. Para cada precisão, a amostra usou 12 matrizes inteiras invertíveis por ordem, incluindo seis afins em cada uma das ordens 3 e 4. Python com semente 3012 forneceu determinantes inteiros e inversas racionais. Para as bases, verificamos ortogonalidade, norma unitária e sinal do determinante.

#### spec_gaps_found

Os perfis são configurações iniciais. A perspectiva usa distância próxima 0,1 e plano distante infinito por padrão. A ortográfica usa 0 e 1. A vista rejeita direções normalizadas cujo produto vetorial com a vertical normalizada tenha comprimento de até oito vezes o epsilon do tipo. O mapeamento de tela aceita coordenadas fora da viewport e exige W positivo. A profundidade de janela é crescente na viewport e o Z reverso é codificado uma única vez na matriz.

A decomposição TRS só recupera a paridade dos sinais da escala. Se houver reflexão, o sinal negativo fica no eixo X. Cada par de eixos normalizados deve ter produto escalar com módulo de até 32 vezes o epsilon do tipo. A composição admite escala zero. A decomposição devolve `none` nesse caso, em matrizes não afins ou não finitas, em caso de cisalhamento acima da tolerância ou de comprimento de eixo fora do intervalo finito do tipo.

Para rotações, adotamos quaternions unitários de Hamilton em ordem xyzw e rotações ativas. Um quarto de volta positivo em torno de +Z leva +X a +Y. A composição segue a ordem de aplicação. Em direções opostas, o produto vetorial com o eixo coordenado menos alinhado define uma meia-volta determinística. A interpolação limita o peso a [0, 1] e trata NaN como zero.

A transformação de normais preserva a magnitude calculada pela inversa transposta. Para obter comprimento unitário, aplicar `normalize_or_zero` ao valor retornado. A parte linear usa tantos eixos quanto o vetor recebido. As três operações pressupõem uma matriz linear ou afim e ignoram a última linha homogênea. A divisão por w fica para projeção.

A Fase 30 §2 remete a inversão à biblioteca e deixa em aberto o critério numérico. Para evitar um limite absoluto de determinante, a inversão rejeita pivôs até `16 * F64_EPSILON` vezes o maior módulo da linha após equilibrar as colunas da parte ativa. A ortonormalização usa o mesmo fator no comprimento residual após normalizar a entrada. Ambas retornam opcionais. Em 4×4 a ortonormalização trata as quatro colunas como base 4D. Para preservar a translação, o chamador deve fornecer só a parte linear.

### Revisão 11 — sobrecargas vetoriais e operações de superfície

- `clamp` admite limites escalares ou vetoriais independentes em vetores e SIMD. Os argumentos são avaliados uma vez, na ordem de escrita.
- `std.math` reutiliza as operações escalares em `lerp`, `approx_equal` e `fma`. A [resolução de sobrecargas](../../tests/overload/float_literal_context.tn) adia a escolha da largura dos literais de ponto flutuante até selecionar a função.
- `project_onto`, `slide` e `reflect` aceitam vetores de referência não unitários. `refract` devolve zero para reflexão interna total. O [manual](../../manual/09-stdlib.md#vector-interpolation-and-surfaces) detalha os casos degenerados e a orientação da normal.

#### Validação da revisão 11

Windows x64 com LLVM, em 16/12/2026. Os 130 testes de `tests/vectors`, 29 de `tests/layers/math*.tn` e 19 de `tests/overload` passaram com GC e sem GC em `-O0` e `-O2`. Cada configuração verificou 87 saídas, 78 diagnósticos de compilação e 13 falhas esperadas em execução, num total de 712 verificações.

Também passaram os verificadores `tn test tests/vectors` e `tn test tests/overload` e 17 regressões selecionadas de `driver --test codegen`. Em `-O2 --no-gc`, o exemplo do manual e 144 comparações de superfícies contra cálculos em Python passaram em 2D, 3D e 4D para `f32` e `f64`. A amostra usou a semente 3111 e incluiu 16 casos de reflexão interna total. O backend C congelado foi compilado sem execução diferencial.

### Revisão 10 — construção, acesso e movimento

- [Vetores compostos e colunas explícitas](../../tests/vectors/composition.tn) com validação de tipo e soma das larguras. O construtor diagonal avalia o escalar uma vez.
- [Acesso por linha e coluna](../../tests/vectors/matrix_access.tn) com verificação estática e dinâmica e escrita por índice. O LLVM transpõe também ao regravar campos `row_major`, incluindo os retangulares.
- [Movimento e distância](../../tests/vectors/movement.tn) e [ângulos orientados](../../tests/vectors/movement_angles.tn) em `std.math`. As convenções gráficas futuras continuam no [plano 3D](math-games-3d.md).

#### Validação da revisão 10

Windows x64 com LLVM, em 16/12/2026. Os 118 testes de `tests/vectors` e os 29 de `tests/layers/math*.tn` passaram com GC e sem GC em `-O0` e `-O2`. Cada configuração incluiu 73 saídas verificadas, 61 diagnósticos de compilação e 13 falhas esperadas com mensagem conferida, totalizando 588 verificações. O executor usou as opções específicas declaradas pelos testes. Também passaram `tn test tests/vectors`, 11 regressões selecionadas de `driver --test codegen` e o exemplo do manual de movimento. O backend C congelado foi compilado sem execução diferencial.

### Revisão 9 — 2026-12-16

- [Produto matricial composto e negação](../../tests/vectors/compound_algebra.tn) compartilham as operações de coluna do HIR. A multiplicação de vetores continua por componente.
- [Normas estáveis](../../tests/vectors/stable_norms.tn) em `f32` e `f64`, inclusive quando só a direção é representável. `normalize_or_zero` cobre zero, NaN e infinito.
- [Escrita em vetores e escalares](../../tests/vectors/vector_writes.tn) com avaliação única dos índices, escrita simultânea e validação de acesso, limites, formato e destinos duplicados.
- O backend de referência é LLVM. A [proposta de câmera e projeção](math-games-3d.md) fica no P1 de jogos.

#### Validação da revisão 9

Windows x64, LLVM, 16/12/2026. Os 99 arquivos de `tests/vectors` e os 29 de `tests/layers/math*.tn` foram verificados em cada configuração. Os casos positivos foram compilados e executados com comparação de stdout. Os negativos exigiram os diagnósticos previstos ou uma saída não zero com a mensagem esperada.

| Configuração | Saída | Diagnóstico | Erro em execução | Total |
| --- | ---: | ---: | ---: | ---: |
| GC, `-O0` | 69 | 49 | 10 | 128 |
| Sem GC, `-O0` | 69 | 49 | 10 | 128 |
| GC, `-O2` | 69 | 49 | 10 | 128 |
| Sem GC, `-O2` | 69 | 49 | 10 | 128 |

A primeira rodada do executor local ignorou as diretivas de dois arquivos e restringiu os códigos de saída de falha a 255. Os totais incorporam a repetição dos 12 casos por configuração com `--partial-moves` para `mask_array_slice`, `--target-feature=+avx2` para `simd_native_target_feature` e validação das mensagens dos dez abortos do Windows. Nenhum caso foi contado duas vezes.

Também passaram `tn test tests/vectors` (99), 11 testes selecionados de `driver --test codegen` e, em cada configuração, uma conferência independente de 86 resultados numéricos com `math.hypot` do Python e produtos de matrizes por soma de produtos. O backend C congelado foi compilado, sem execução diferencial.

### Registro histórico da auditoria de outubro de 2026

- Entregue: `vec<T,N>`/`mat<T,R,C>` com dimensões estáticas, aliases, construtores (splat/colunas/diagonal nas formas-alias), componentes e swizzles, aritmética componente a componente com broadcast, `dot/cross/length/normalize`, `transpose`, `mat*vec`/`mat*mat`, math componente a componente; lowering C e LLVM.
- Divergências: E3001/E3002/E3004 não são emitidos para os casos reais (saem E0301/E0206); composição `vecN(v, s)` ausente (diagnosticada); §3 (nós HIR/MIR) STALE; operações de alto nível expandidas já em HIR; layout C × LLVM × `size_of` divergente.
- Pendente (severidade alta): indexação sem bounds check; `-v`, `~v`, `==`, `%`/bitops de float aceitos e quebrando nos backends; dupla/múltipla avaliação de operandos; elemento não numérico aceito; layout/overflow de lanes.
- Testes: `tests/vectors/*.tn` sem `.expected` (check-only); nenhum teste compile-fail de E3001-E3004/E0307.
- Decisão do usuário: ESPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.

**Contestação do banner (auditoria):** "indexing" é falsa em parte (sem bounds check estático nem dinâmico, P30.2.11/12); "all with C scalar and LLVM lowering" é falsa para `-v`/`==`/`%`/bitops (P30.2.14-17); a regra §2 "HIR/MIR preserve high-level operations" é falsa para matriz e builtins (P30.6.6). A classe do banner (Done) foi mantida; a spec não foi corrigida.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-03 | Operador aceito para tipos sem semântica | A30-02, A30-04 |
| RC-11 | Aritmética de layout | A30-05, A30-08 |
| RC-13 | SIMD | A30-01 |
| RC-21 | Dupla avaliação de operandos | A30-03 |
| — | sem causa-raiz atribuida | A30-11, A30-06, A30-13, A30-07, A30-09, A30-10, A30-12 |

<!-- rc:end -->

- Veredictos: OK 9, PARTIAL 6, DEVIATES 12, MISSING 5, UNTESTED 1, STALE 2, UNVERIFIED 1 (total 36 regras).
- Banner (verificação, §3 da auditoria):

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "aliases (`vec2/3/4`/`ivec*`/`uvec*`/`mat2/3/4`)" | verdadeira | `check.rs:2377-2394` |
| "constructors (splat/columns/diagonal)" | parcial | splat/diagonal só nas formas alias (`vecN(s)`, `matN(s)`); `vec<T,N>(…)`/`mat<T,R,C>(…)` não; composição (§2) ausente |
| "component access and swizzles" | verdadeira | L13437 |
| "indexing" | falsa em parte | sem bounds check (P30.2.11/12) |
| "component-wise arithmetic with scalar broadcasting" | verdadeira p/ `+-*/`; `%`/bit/shift falham tarde | P30.2.14 |
| "`dot/cross/length/length_squared/normalize`" | verdadeira p/ float; `length(ivec)` inválido em LLVM | P30.2.20 |
| "matrices (`transpose`, `mat*vec`, `mat*mat`, `+`/`-`, matrix-scalar `*`/`/`)" | verdadeira | `matrix_math` |
| "component-wise math built-ins (… `min/max/clamp`)" | verdadeira p/ float | `component_math` |
| "all with C scalar and LLVM lowering" | verdadeira p/ float; falsa p/ neg/`==`/`%`/bitops | P30.2.14-17 |
| "Revision 3 (frozen)... `matN(...)` frozen" | verdadeira | P30.2.7 |
| §2 "HIR/MIR preserve high-level operations" | falsa p/ matriz e builtins | P30.6.6 |

- Contestação do banner: "indexing" é falsa em parte (sem bounds check estático nem dinâmico, P30.2.11/12); "all with C scalar and LLVM lowering" é falsa para `-v`/`==`/`%`/bitops (P30.2.14-17); a regra §2 "HIR/MIR preserve high-level operations" é falsa para matriz e builtins (P30.6.6). A classe do banner (Done) foi mantida; a spec não foi corrigida.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A30-01** (alta, impl-defect) — Índice `v[i]` sem bounds check estático nem dinâmico (C `.f[idx]`, LLVM `extractelement`) — regras: P30.2.11/12; dono: ty `check_index`, codegen-c/llvm `index_any`
  - **A30-02** (alta, impl-defect) — `-v`, `~v`, `v == v`, `v < v`, `v % v`(float), `v & v`(float) aceitos pelo checker; C/LLVM falham ou geram IR inválida — regras: P30.2.14-17; dono: ty `check_binary/check_unary`
  - **A30-03** (alta, impl-defect) — **Dupla/múltipla avaliação de operandos**: `length(f())` avalia `f()` 2×, `normalize(f())` 3×, `length_squared` 2×, `m * v` relowera `m` por coluna e clona `v`; math lane a lane relowera cada arg N× (`hir/lower.rs:4992-5040`, `53… — regras: P30.2.18/20/22; dono: hir `lower_vec_builtin`, `lower_matrix_binary`, `lower_component_math`
  - **A30-04** (alta, impl-defect) — Elemento não numérico em `vec/mat` e `abs/sqrt/floor/length` sobre inteiro/outros aceitos; IR LLVM inválida e C diverge — regras: P30.2.4/18/20; dono: ty
  - **A30-05** (alta, impl-defect) — Layout: C `struct{T f[N]}` (sem `aligned`) ≠ LLVM `<N x T>`; `size_align` com `align` não potência de 2 (`extended = align.max(align_up(total,16))`; ex. `vec<f32,12>` ⇒ extended 48 ⇒ `align_up(48,48)` = 80); `lanes as u32` trunca… — regras: P30.6.5; dono: ty `layout.rs:38-58, 513-535`, codegen-c `items.rs:511`
  - **A30-06** (média, impl-defect) — E3004 nunca emitido p/ swizzle; E3001/E3002 nunca p/ mismatch real; sem nenhum teste compile-fail de E3001-E3004/E0307 em vetores — regras: P30.2.10/21/23/24; dono: ty + tests/vectors
  - **A30-07** (média, test-missing) — Fixtures `tests/vectors/*.tn` sem `.expected` (check-only); cobertura de execução só por Rust — regras: P30.6.8; dono: tests
  - **A30-08** (média, impl-defect) — Matrix/vec: sem limite superior de lanes ⇒ IR/C gigante (`vec<f32,1000000>`) — regras: P30.2.5; dono: ty
  - **A30-11** (média, design-open) — Política de overflow/shift/div0 inteira vetorial indefinida (design L1856) — regras: P30.6.8; dono: design/Fase 33
  - **A30-09** (baixa, spec-defect) — Composição `vecN(v, s)` ausente — regras: P30.2.6; dono: hir/ty
  - **A30-10** (baixa, spec-defect) — `mat OP scalar` aceita `+ - %` e `s / m` — regras: P30.2.25; dono: ty
  - **A30-12** (baixa, spec-defect) — Spec §3 desatualizada (nós/rvalues) — regras: P30.3.1/2; dono: docs

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P30.2.1 | OK | `ty/src/kind.rs` (variantes), `check.rs:2470`; `codegen.rs:vector_math` | — |
| P30.2.2 | OK | `check.rs:2339 lane_count`, `2446-2500`; `tests/vectors/explicit_ctors.tn` (check-only) — Aceita `native` (Fase 34) e const nomeada | `tests/vectors/explicit_ctors.tn` |
| P30.2.3 | OK | `check.rs:2377-2394 alias_lanes`, `8197 vector_ctor_spec` — `mat*` só quadradas `f32`; sem `mat2x3` (spec não exige) | — |
| P30.2.4 | MISSING | `check.rs:2459-2470`: `elem = self.lower_type(&args[0])` sem validação; `elem_bits` L2354 cai em `_ => 32` — `vec<string,3>`, `vec<bool,2>`, `vec<Foo,4>` aceitos pelo checker; falha tardia em backend. **Alta** | — |
| P30.2.5 | PARTIAL | `check.rs:2463-2466` (`<= 0` ⇒ E3003), `2488-2492` (E3002) — Sem **limite superior** (`vec<f32,4294967296>` aceito); ver P30.6.5 | — |
| P30.2.6 | DEVIATES | `check.rs:12585-12606`: só 1 ou `lanes` escalares; vetor como argumento ⇒ E0301 — Composição (spec §2, §5.3) não implementada; diagnosticada (não silenciosa) | — |
| P30.2.7 | OK | `check.rs:8099-8135 check_matrix_ctor`; `matrix_math` | — |
| P30.2.8 | PARTIAL | `check.rs:8137-8194`: exige exatamente N / R*C escalares — Sem splat/diagonal na forma explícita (diverge das aliases); `hir/lower.rs:5086` preenche com zero se faltar arg (inalcançável após E0307) | — |
| P30.2.9 | OK | `kind.rs:208`, `check.rs:13437`; `tests/vectors/basic.tn`, `vector_math` — `rgba` também aceito e conjuntos misturáveis (`xg`) — não está na spec | `tests/vectors/basic.tn` |
| P30.2.10 | DEVIATES | `check.rs:13447-13452` emite **E0206** "no component or swizzle"; E3004 só em `shuffle` simd (`check.rs:7834`) — E3004 da Fase 30 nunca emitido; sem teste | — |
| P30.2.11 | MISSING | `check.rs:13615-13621` (`Vector`): só `check_index_operand`; o ramo `Array` (L13573-13597) é o único com E0301 — `v3[7]` aceito. **Alta** | — |
| P30.2.12 | MISSING | C: `codegen-c/src/body.rs:2548-2556` `((expr).f[idx])` sem `tn_bounds_check`; LLVM: `codegen-llvm/src/body.rs:4233-4247` `extractelement` direto — Leitura fora do limite: UB em C, `poison` em LLVM. Spec §5.7 diz que "dynamic indices are bounds-checked". **Alta (miscompila/sem memória segura)** | — |
| P30.2.13 | OK | `check.rs:8267-8300`; `hir/lower.rs:3043`; `mir/lower.rs:2444`; `vector_math` | — |
| P30.2.14 | DEVIATES | `check.rs:7612-7636`: `Rem` entra em `check_vector_binop`; bit/shift: `expect(l,r); l` L7632; `codegen-c/src/lib.rs:149 c_binop` + `body.rs:1459` — `vec_f32 % vec_f32` ⇒ C `%` em `float` (erro cc); `vec_f32 & vec_f32` ⇒ `and <4 x float>` IR inválida; sem diagnóstico no checker. **Alta** (aceita; falha tardia) | — |
| P30.2.15 | MISSING | `check.rs:7597-7611`: `expect(l,r)` ⇒ `bool`; HIR `Expr::Binary` (não `VecBinOp`, pois `ty=bool`); MIR `Rvalue::Binary(Eq, vec, vec)`; C `(a == b)` em struct; LLVM `icmp eq <struct>` — Aceito pelo checker, backend quebra. Spec silente. **Alta** | — |
| P30.2.16 | DEVIATES | `check.rs:8302 check_unary` devolve `t`; HIR `Expr::Unary` L3087 (sem ramo vetor); C `({"-"}{a})` em struct (`body.rs:1044`); LLVM `unary()` L4203: `sub <N x i32> 0, v`/`fneg` — C: erro de compilação em qualquer elemento; LLVM: IR inválida p/ int (constante escalar `0` p/ tipo vetor). Sem teste. **Alta** | — |
| P30.2.17 | MISSING | `check_unary` L8310: `Not` exige bool; `BitNot => t` — `~ivec3` ⇒ `xor <3 x i32> v, -1` (IR inválida) / C struct | — |
| P30.2.18 | PARTIAL | `check.rs:7962-7969` (qualquer tipo: `Some(check_expr(args[0]))`), `hir/lower.rs:5207-5263`, `component_math` — Sem restrição a float: `abs(ivec3)`, `sqrt(5)`, `floor("a")` aceitos; LLVM `llvm.fabs.f32(i32)` inválido, C converte (`tn_abs_f32(int)`) ⇒ **divergência C×LLVM**. **Alta** | — |
| P30.2.19 | PARTIAL | `check.rs:7971-7991` `expect(a,b)`; sem restrição de tipo — `min(true,false)` aceito. Misto escalar/vetor ⇒ erro (Open decision §12, ainda aberta) | — |
| P30.2.20 | PARTIAL | `check.rs:7992-8085`; `hir/lower.rs:4930-5075`; `vector_math_builtins` — `length(ivec3)` ⇒ `FloatSqrt` sobre `i32` (checker devolve `elem`=int): LLVM `llvm.sqrt.f32(i32)` inválido, C `tn_sqrt_f32(int)` ok ⇒ divergência. `normalize` exige float (OK). Sem rejeição de elemento não numérico em `dot` | — |
| P30.2.21 | DEVIATES | `check.rs:7999-8003` só `cross`≠3; `self.expect(b,a)` ⇒ **E0301** para lanes distintas | — |
| P30.2.22 | OK | `check.rs:8216-8265`, `hir/lower.rs:5392-5470`; `matrix_math` — `+ - * /` matriz-matriz `Div` rejeitado (E0301) | — |
| P30.2.23 | DEVIATES | `check.rs:8228-8250` chama `self.mismatch` ⇒ **E0301** — E3002 só para aridade/`transpose` | — |
| P30.2.24 | DEVIATES | `check.rs:8278-8284` ⇒ `mismatch` ⇒ E0301 — Spec §6.1 cita como "type error"; código E3001 não emitido | — |
| P30.2.25 | DEVIATES | `check.rs:8252-8261`: qualquer `BinOp`; `lower_matrix_binary` L5439-5470 — `m + 1.0`, `1.0 - m`, `s / m`, `m % s` aceitos | — |
| P30.2.26 | UNVERIFIED | não verifiquei `is_copy` para Vector/Matrix (`ty/src/cx.rs`) — Sem teste de cópia | — |
| P30.3.1 | STALE | reais: `VecCtor{splat}`, `VecSwizzle`, `VecBinOp`, `VecReduceAdd`, `FloatSqrt`, `MatCtor{cols}`, `MatColumn`, `MathUnary/MathBinary` (`hir/src/data.rs:372-430`) — Não existem `VecShuffle`, `MatMul`, `VecIntrinsic`, `VecSplat` (splat é flag de `VecCtor`/`VecSplat` enum em MIR) | — |
| P30.3.2 | STALE | reais: `Rvalue::VectorBinOp{splat: VecSplat}`, `VectorSwizzle`, `VectorReduceAdd`, `VectorCtor`, `MatrixCtor` (`mir/src/data.rs:230`; `mir/src/dump.rs:135`) — **`MatrixMul` não existe** | — |
| P30.6.6 | DEVIATES | `hir/lower.rs:5345-5470`: `mat*vec`, `mat*mat`, `dot`, `length`, `normalize`, `cross`, `clamp`, `min/max` componente a componente são **expandidos em HIR** para `VecBinOp`/`VecSwizzle`/`VecCtor` por coluna/lane — DoD §9.5 (visível em `--emit-hir/mir`) só vale para elementwise. UNVERIFIED teste de `--emit` | — |
| P30.6.5 | DEVIATES | `ty/src/layout.rs:38-43`: Vector `vec3<f32>` ⇒ (16,16); C `tn_vec` = `struct{T f[N]}` **sem `aligned`** (`items.rs:511-517`) ⇒ `sizeof`=12, align 4; LLVM `<3 x float>` alloc 16/align 16 — Tamanho/alinhamento divergem entre C, LLVM e `size_of`. Ver §6 | — |
| P30.5.1 | OK | `codegen-llvm/src/types.rs:729-732` | — |
| P30.5.2 | DEVIATES | `types.rs:925-942 splat_vector`: cadeia de N `insertelement`, sem `shufflevector` — Semântica igual; IR O(N) | — |
| P30.5.3 | DEVIATES | `body.rs:2318-2358`: reduce intrinsic só p/ inteiros; float: cadeia sequencial ordenada de `fadd` (extractelement) — Ordem igual à do C (`a+b+c`): paridade OK. Divergência da tabela §5.7 | — |
| P30.5.4 | OK | `items.rs:511-517` — Nome usa `TyId` interno | — |
| P30.6.8 | PARTIAL | `check_both` nos 5 testes citados — **Sem teste** p/ int overflow, div/rem por zero, shifts, `%` float, neg, índice OOB | — |
| P30.6.7 | UNTESTED | `analyses/src/mir_init.rs:857`, `queries.rs:428`, `mir/src/walk.rs:30` cobrem `VectorBinOp`; não confirmei `VectorCtor/Swizzle/ReduceAdd/MatrixCtor` em `rvalue_operands` — Sem teste mir-check dedicado | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3001 | §7 dims/elemento incompatíveis | `check.rs:2450` (aridade `vec`), `8003/8013` (`cross/dot`), `8032` (`length`), `8071` (`normalize`) | nenhum | DEVIATES: mismatch real de lanes vai p/ E0301; sem teste |
| E3002 | §7 mult. incompatível | `check.rs:2474/2484/2491` (`mat<>`), `8049` (`transpose`) | nenhum | DEVIATES: `mat*mat`/`mat*vec` ⇒ E0301 |
| E3003 | §7 lane/row/col inválido | `check.rs:2458/2465` (vec), simd/mask/widen (outros usos) | nenhum p/ vec | UNTESTED; semântica de código sobrecarregada (widen/narrow, simd_load) |
| E3004 | §7 swizzle fora de faixa | só `check.rs:7834/7847` (`shuffle` simd) | nenhum | **Declarado e nunca emitido p/ swizzle de vec** (usa E0206) |
| E0307 | §7 (existente) | `check.rs:12600`, `8128`, `8149/8180` (ctor aridade); builtins `arity_err` | nenhum em `tests/vectors` | UNTESTED |
| E0206 | (órfão p/ a Fase 30) | `check.rs:13447` swizzle inválido | nenhum | órfão: deveria ser E3004 |
| E0301 | (órfão) | `check.rs:8278` etc. | nenhum | órfão p/ vec/mat |

## 5. Mapa de implementação (informativo)

- Mapa de código (regras não-OK): checker `crates/ty/src/check.rs` (`check_binary` L7597 → adicionar rejeição de operadores/elementos; `check_unary` L8302; `check_index` L13548 braço `Vector/Simd`; `lower_vector_type` L2447 → validar `elem` numérico e teto de lanes); HIR `crates/hir/src/lower.rs` (introduzir `let`-binding/temporário ao duplicar operando em `lower_vec_builtin`, `mat_vec_mul_hir`, `lower_component_math`); backends `index_any` (C `body.rs:2546`, LLVM `body.rs:4233`) → `tn_bounds_check`/`icmp`+`trap`.
- Tipos Rust existentes: `TyKind::Vector/Matrix`, `Expr::VecCtor/VecSwizzle/VecBinOp/MatCtor/MatColumn`, `Rvalue::VectorBinOp{splat:VecSplat}`, mapa `CheckResult.matrix_cols`.
- Exemplo trabalhado: `let n = normalize(f());` — fonte → HIR (3 chamadas de `f`) mostra o defeito; ideal v2 para mostrar o temporário único.
- Incógnitas: política numérica (overflow/shift/div0) para vetores inteiros; se `v == v` deve ser `mask`/`bool`/proibido; semântica de `size_of(vec3)` (12 vs 16) frente a FFI.

## 6. Incrementos

_(a spec não define incrementos I1…In para esta fase)_

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Done — `vec<T,N>`/`mat<T,R,C>` with compile-time
> dimensions, aliases (`vec2/3/4`/`ivec*`/`uvec*`/`mat2/3/4`), constructors
> (splat/columns/diagonal), component access and swizzles, component-wise
> arithmetic with scalar broadcasting, indexing, the vector math built-ins
> `dot`/`cross`/`length`/`length_squared`/`normalize`, matrices (`transpose`,
> `mat*vec`, `mat*mat`, element-wise `+`/`-`, matrix-scalar `*`/`/`), and the
> component-wise math built-ins
> (`sqrt`/`abs`/`sin`/`cos`/`tan`/`floor`/`ceil`/`round`/`min`/`max`/`clamp`) —
> all with C scalar and LLVM `<N x T>`/`[C x <R x T>]` lowering.
~~~~

## 8. Histórico de revisões

### rev 6 (2026-10-18) — teto de lanes de `vec`/`mat` (A30-08, D2/RC-11)

**Spec change** (fase 30 rev 5→6, CHANGELOG): o teto de lanes de `vec`/`mat`
fecha a metade "lane ceiling" da RC-11 que a `ROOT_CAUSES.md` deixara pendente de
uma Decision Matrix (a metade do alinhamento já fora resolvida pelo D2/rev 5).
`vec<T,N>` exige `N` em `1..=64` (qualquer `N`; `vec3` segue legal) e
`mat<T,R,C>` exige `R,C ≥ 1` e `R·C ≤ 64`; o tamanho total fica então ≤ 512 B.
Violação é **E3003** (o mesmo código do teto de `simd<T,N>` da fase 34 e da §7,
sem código novo). Antes `vec<f32, 1000000>` era aceito e as backends emitiam um
agregado C / `<1000000 x float>` gigantes. Enforcement em
`ty/check.rs::lower_vector_type`; fixtures `tests/vectors/vec_lane_ceiling.tn`,
`mat_lane_ceiling.tn` (compile-fail E3003) e `lane_ceiling_limits.tn`
(+`.expected`, limites exatos nas duas backends).

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 3 (frozen) — rev 3 freezes the `matN(...)` constructor convention
> (`N` column vectors, or a single scalar diagonal) and closes that open item;
> rev 2 moves `distance`/`reflect`/`lerp` from
> "In scope" to "Out of scope"/Open decisions (they were never implemented; the
> banner was inconsistent with the code). Recorded in `docs/plans/CHANGELOG.md`.
~~~~
