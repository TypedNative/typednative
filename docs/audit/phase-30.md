# Auditoria — Phase 30 Native Vectors & Matrices

## 0. Cabeçalho
- spec: `docs/plans/phase-30-vectors-matrices.md`, Revision 3 (frozen). Banner: "Done — `vec<T,N>`/`mat<T,R,C>` com dimensões em tempo de compilação, aliases ..., constructors (splat/columns/diagonal), component access and swizzles, ... all with C scalar and LLVM `<N x T>`/`[C x <R x T>]` lowering."
- designs: `docs/design/native-vector-matrix-simd.md` (§§5, 13–20, 47, 53, 55), roadmap (ver `design-native-vector-matrix-simd.md`).
- código verificado (esta sessão):
  - `crates/ty/src/check.rs`: `lower_vector_type` L2377-2500, `lane_count` L2339, `check_binary` L7597, `check_matrix_binop` L8216, `check_vector_binop` L8267, `check_vec_math_builtin` L7955-8085, `intern_matrix` L8086, `check_explicit_lane_ctor/matrix_ctor` L8137-8194, `vector_ctor_spec` L8197, `check_index` L13548, componentes/swizzle L13437, `check_unary` L8302.
  - `crates/ty/src/kind.rs:208 vec_swizzle_lanes`; `crates/ty/src/layout.rs:38-58, 513-535`.
  - `crates/hir/src/data.rs:372-420` (`VecCtor/VecSwizzle/VecBinOp/VecReduceAdd/FloatSqrt/MatCtor/MatColumn`), `crates/hir/src/lower.rs` (`Binary` L2996-3050, `lower_matrix_binary` L5392, `mat_vec_mul_hir` L5345, builtins L4930-5075, `lower_component_math` L5207).
  - `crates/mir/src/lower.rs:2444 VecBinOp`, `data.rs:230 Rvalue::VectorBinOp`, `Rvalue::VectorCtor/VectorSwizzle/VectorReduceAdd/MatrixCtor`.
  - `crates/codegen-c/src/body.rs:1428-1500, 2272-2330, 2546`, `items.rs:511-533`; `crates/codegen-llvm/src/body.rs:2241-2330, 3460-3560, 4063, 4197, 4233`, `types.rs:729, 925, 981`.
- testes: `tests/vectors/{basic,math,math_componentwise,matrices,explicit_ctors}.tn` (todos `//@ run-pass` **sem** `.expected`: o runner `tn test` só faz check — `crates/driver/src/test_runner.rs:1-15`); execução real só em `crates/driver/tests/codegen.rs`: `vector_math` L4724, `vector_math_builtins` L4748, `matrix_math` L4769, `component_math` L4787, `explicit_vector_ctors` L6981 (`check_both`: C vs LLVM). **Nenhum** teste compile-fail para E3001-E3004 em `tests/` nem em `crates/*/tests` (`rg E300[1-4]` fora de `check.rs` = vazio).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P30.2.1 | `TyKind::Vector(elem,lanes)` / `Matrix(elem,r,c)` com `i64` | §2/§3 | OK | `ty/src/kind.rs` (variantes), `check.rs:2470`; `codegen.rs:vector_math` | |
| P30.2.2 | Argumento inteiro de tipo `vec<f32,3>` (`Const(i64)`) | §2/§5.1 | OK | `check.rs:2339 lane_count`, `2446-2500`; `tests/vectors/explicit_ctors.tn` (check-only) | Aceita `native` (Fase 34) e const nomeada |
| P30.2.3 | Aliases `vec2-4/ivec/uvec/mat2-4` | §2 | OK | `check.rs:2377-2394 alias_lanes`, `8197 vector_ctor_spec` | `mat*` só quadradas `f32`; sem `mat2x3` (spec não exige) |
| P30.2.4 | Elemento de `vec`/`mat` deve ser escalar numérico | §4 (impl.) / E3001 | MISSING | `check.rs:2459-2470`: `elem = self.lower_type(&args[0])` sem validação; `elem_bits` L2354 cai em `_ => 32` | `vec<string,3>`, `vec<bool,2>`, `vec<Foo,4>` aceitos pelo checker; falha tardia em backend. **Alta** |
| P30.2.5 | Lanes/rows/cols positivos, E3003/E3002 | §5.1.3/§7 | PARTIAL | `check.rs:2463-2466` (`<= 0` ⇒ E3003), `2488-2492` (E3002) | Sem **limite superior** (`vec<f32,4294967296>` aceito); ver P30.6.5 |
| P30.2.6 | `vecN(...)`: componentes, splat, **composição** `vec3(xy, z)` | §2/§5.3 | DEVIATES | `check.rs:12585-12606`: só 1 ou `lanes` escalares; vetor como argumento ⇒ E0301 | Composição (spec §2, §5.3) não implementada; diagnosticada (não silenciosa) |
| P30.2.7 | `matN(c0..cN-1)` / `matN(s)` diagonal (rev 3, frozen) | §2 | OK | `check.rs:8099-8135 check_matrix_ctor`; `matrix_math` | |
| P30.2.8 | `vec<T,N>(...)`/`mat<T,R,C>(...)` explícitos | (banner Fase 42) | PARTIAL | `check.rs:8137-8194`: exige exatamente N / R*C escalares | Sem splat/diagonal na forma explícita (diverge das aliases); `hir/lower.rs:5086` preenche com zero se faltar arg (inalcançável após E0307) |
| P30.2.9 | Acesso `.x/.y/.z/.w` e swizzles | §2/§5.2.4 | OK | `kind.rs:208`, `check.rs:13437`; `tests/vectors/basic.tn`, `vector_math` | `rgba` também aceito e conjuntos misturáveis (`xg`) — não está na spec |
| P30.2.10 | Swizzle fora de faixa ⇒ **E3004** | §4/§7 | DEVIATES | `check.rs:13447-13452` emite **E0206** "no component or swizzle"; E3004 só em `shuffle` simd (`check.rs:7834`) | E3004 da Fase 30 nunca emitido; sem teste |
| P30.2.11 | Indexação estática `v[i]`: índice constante `< len` | §2/§5.2.3 | MISSING | `check.rs:13615-13621` (`Vector`): só `check_index_operand`; o ramo `Array` (L13573-13597) é o único com E0301 | `v3[7]` aceito. **Alta** |
| P30.2.12 | Indexação dinâmica com bounds check | §2/§5.7 | MISSING | C: `codegen-c/src/body.rs:2548-2556` `((expr).f[idx])` sem `tn_bounds_check`; LLVM: `codegen-llvm/src/body.rs:4233-4247` `extractelement` direto | Leitura fora do limite: UB em C, `poison` em LLVM. Spec §5.7 diz que "dynamic indices are bounds-checked". **Alta (miscompila/sem memória segura)** |
| P30.2.13 | `+ - * /` componente a componente + broadcast simétrico | §2/§11.4 | OK | `check.rs:8267-8300`; `hir/lower.rs:3043`; `mir/lower.rs:2444`; `vector_math` | |
| P30.2.14 | Operadores não listados em vetor (`%`, `&`,`|`,`^`,`<<`,`>>`) | (implícita §2) | DEVIATES | `check.rs:7612-7636`: `Rem` entra em `check_vector_binop`; bit/shift: `expect(l,r); l` L7632; `codegen-c/src/lib.rs:149 c_binop` + `body.rs:1459` | `vec_f32 % vec_f32` ⇒ C `%` em `float` (erro cc); `vec_f32 & vec_f32` ⇒ `and <4 x float>` IR inválida; sem diagnóstico no checker. **Alta** (aceita; falha tardia) |
| P30.2.15 | Comparação `== != < ...` de vec/mat | (não definido) | MISSING | `check.rs:7597-7611`: `expect(l,r)` ⇒ `bool`; HIR `Expr::Binary` (não `VecBinOp`, pois `ty=bool`); MIR `Rvalue::Binary(Eq, vec, vec)`; C `(a == b)` em struct; LLVM `icmp eq <struct>` | Aceito pelo checker, backend quebra. Spec silente. **Alta** |
| P30.2.16 | Unário `-v` (spec §2 "unary -") | §2 | DEVIATES | `check.rs:8302 check_unary` devolve `t`; HIR `Expr::Unary` L3087 (sem ramo vetor); C `({"-"}{a})` em struct (`body.rs:1044`); LLVM `unary()` L4203: `sub <N x i32> 0, v`/`fneg` | C: erro de compilação em qualquer elemento; LLVM: IR inválida p/ int (constante escalar `0` p/ tipo vetor). Sem teste. **Alta** |
| P30.2.17 | `~v`, `!v` em vetor | — | MISSING | `check_unary` L8310: `Not` exige bool; `BitNot => t` | `~ivec3` ⇒ `xor <3 x i32> v, -1` (IR inválida) / C struct |
| P30.2.18 | `sqrt/abs/sin/cos/tan/floor/ceil/round/(trunc)` componente a componente | §2 | PARTIAL | `check.rs:7962-7969` (qualquer tipo: `Some(check_expr(args[0]))`), `hir/lower.rs:5207-5263`, `component_math` | Sem restrição a float: `abs(ivec3)`, `sqrt(5)`, `floor("a")` aceitos; LLVM `llvm.fabs.f32(i32)` inválido, C converte (`tn_abs_f32(int)`) ⇒ **divergência C×LLVM**. **Alta** |
| P30.2.19 | `min/max/clamp` | §2 | PARTIAL | `check.rs:7971-7991` `expect(a,b)`; sem restrição de tipo | `min(true,false)` aceito. Misto escalar/vetor ⇒ erro (Open decision §12, ainda aberta) |
| P30.2.20 | `dot`, `cross` (3 lanes), `length`, `length_squared`, `normalize` | §2 | PARTIAL | `check.rs:7992-8085`; `hir/lower.rs:4930-5075`; `vector_math_builtins` | `length(ivec3)` ⇒ `FloatSqrt` sobre `i32` (checker devolve `elem`=int): LLVM `llvm.sqrt.f32(i32)` inválido, C `tn_sqrt_f32(int)` ok ⇒ divergência. `normalize` exige float (OK). Sem rejeição de elemento não numérico em `dot` |
| P30.2.21 | `cross`/`dot` com lanes diferentes ⇒ E3001 | §7 | DEVIATES | `check.rs:7999-8003` só `cross`≠3; `self.expect(b,a)` ⇒ **E0301** para lanes distintas | |
| P30.2.22 | `mat*vec`, `mat*mat`, `mat*s`, `mat/s`, `transpose`, `+`/`-` | §2/§4 | OK | `check.rs:8216-8265`, `hir/lower.rs:5392-5470`; `matrix_math` | `+ - * /` matriz-matriz `Div` rejeitado (E0301) |
| P30.2.23 | Incompatibilidade de `mat*mat`/`mat*vec` ⇒ **E3002** | §4/§7 | DEVIATES | `check.rs:8228-8250` chama `self.mismatch` ⇒ **E0301** | E3002 só para aridade/`transpose` |
| P30.2.24 | `vec3+vec4` ⇒ **E3001** | §4/§6.1/§7 | DEVIATES | `check.rs:8278-8284` ⇒ `mismatch` ⇒ E0301 | Spec §6.1 cita como "type error"; código E3001 não emitido |
| P30.2.25 | `mat OP escalar` só `*`,`/` | §2 | DEVIATES | `check.rs:8252-8261`: qualquer `BinOp`; `lower_matrix_binary` L5439-5470 | `m + 1.0`, `1.0 - m`, `s / m`, `m % s` aceitos |
| P30.2.26 | Vetor/matriz são `copy` | §4/§6.4 | UNVERIFIED | não verifiquei `is_copy` para Vector/Matrix (`ty/src/cx.rs`) | Sem teste de cópia |
| P30.3.1 | Nós HIR `VecCtor/MatCtor/VecBinOp/VecSplat/VecShuffle/MatMul/VecIntrinsic` | §3 | STALE | reais: `VecCtor{splat}`, `VecSwizzle`, `VecBinOp`, `VecReduceAdd`, `FloatSqrt`, `MatCtor{cols}`, `MatColumn`, `MathUnary/MathBinary` (`hir/src/data.rs:372-430`) | Não existem `VecShuffle`, `MatMul`, `VecIntrinsic`, `VecSplat` (splat é flag de `VecCtor`/`VecSplat` enum em MIR) |
| P30.3.2 | Rvalues MIR `VectorBinOp/VectorShuffle/MatrixMul/VecReduce` | §3 | STALE | reais: `Rvalue::VectorBinOp{splat: VecSplat}`, `VectorSwizzle`, `VectorReduceAdd`, `VectorCtor`, `MatrixCtor` (`mir/src/data.rs:230`; `mir/src/dump.rs:135`) | **`MatrixMul` não existe** |
| P30.6.6 | Operações de alto nível sobrevivem em HIR/MIR | §6.6/§11.6 | DEVIATES | `hir/lower.rs:5345-5470`: `mat*vec`, `mat*mat`, `dot`, `length`, `normalize`, `cross`, `clamp`, `min/max` componente a componente são **expandidos em HIR** para `VecBinOp`/`VecSwizzle`/`VecCtor` por coluna/lane | DoD §9.5 (visível em `--emit-hir/mir`) só vale para elementwise. UNVERIFIED teste de `--emit` |
| P30.6.5 | Padding nunca observável | §6.5/§5.6 | DEVIATES | `ty/src/layout.rs:38-43`: Vector `vec3<f32>` ⇒ (16,16); C `tn_vec` = `struct{T f[N]}` **sem `aligned`** (`items.rs:511-517`) ⇒ `sizeof`=12, align 4; LLVM `<3 x float>` alloc 16/align 16 | Tamanho/alinhamento divergem entre C, LLVM e `size_of`. Ver §6 |
| P30.5.1 | LLVM: `<N x T>`; matriz `[C x <R x T>]` | §5.5 | OK | `codegen-llvm/src/types.rs:729-732` | |
| P30.5.2 | LLVM: broadcast = `insertelement` + `shufflevector` | §5.7 | DEVIATES | `types.rs:925-942 splat_vector`: cadeia de N `insertelement`, sem `shufflevector` | Semântica igual; IR O(N) |
| P30.5.3 | LLVM `dot` = `fmul` + `llvm.vector.reduce.add` | §5.7 | DEVIATES | `body.rs:2318-2358`: reduce intrinsic só p/ inteiros; float: cadeia sequencial ordenada de `fadd` (extractelement) | Ordem igual à do C (`a+b+c`): paridade OK. Divergência da tabela §5.7 |
| P30.5.4 | C: `typedef struct { T f[N]; } tn_vec_*` | §5.5 | OK | `items.rs:511-517` | Nome usa `TyId` interno |
| P30.6.8 | C e LLVM concordam byte a byte (diferencial) | §6.8 | PARTIAL | `check_both` nos 5 testes citados | **Sem teste** p/ int overflow, div/rem por zero, shifts, `%` float, neg, índice OOB |
| P30.6.7 | Verificador MIR aceita todos os rvalues; análises os percorrem | §6.7/§8 | UNTESTED | `analyses/src/mir_init.rs:857`, `queries.rs:428`, `mir/src/walk.rs:30` cobrem `VectorBinOp`; não confirmei `VectorCtor/Swizzle/ReduceAdd/MatrixCtor` em `rvalue_operands` | Sem teste mir-check dedicado |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3001 | §7 dims/elemento incompatíveis | `check.rs:2450` (aridade `vec`), `8003/8013` (`cross/dot`), `8032` (`length`), `8071` (`normalize`) | nenhum | DEVIATES: mismatch real de lanes vai p/ E0301; sem teste |
| E3002 | §7 mult. incompatível | `check.rs:2474/2484/2491` (`mat<>`), `8049` (`transpose`) | nenhum | DEVIATES: `mat*mat`/`mat*vec` ⇒ E0301 |
| E3003 | §7 lane/row/col inválido | `check.rs:2458/2465` (vec), simd/mask/widen (outros usos) | nenhum p/ vec | UNTESTED; semântica de código sobrecarregada (widen/narrow, simd_load) |
| E3004 | §7 swizzle fora de faixa | só `check.rs:7834/7847` (`shuffle` simd) | nenhum | **Declarado e nunca emitido p/ swizzle de vec** (usa E0206) |
| E0307 | §7 (existente) | `check.rs:12600`, `8128`, `8149/8180` (ctor aridade); builtins `arity_err` | nenhum em `tests/vectors` | UNTESTED |
| E0206 | (órfão p/ a Fase 30) | `check.rs:13447` swizzle inválido | nenhum | órfão: deveria ser E3004 |
| E0301 | (órfão) | `check.rs:8278` etc. | nenhum | órfão p/ vec/mat |

## 3. Verificação do banner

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

## 4. Design ↔ spec
- Spec cita design §17 "padding never observable" mas `layout.rs` torna o padding observável via `size_of`/`align_of` (vec3 ⇒ 16/16) enquanto C usa 12/4 (§1 P30.6.5).
- Design §47 (fallback sem const generics) autoritativo: confirmado (arg const builtin).
- Open decisions §12 ainda abertas: aliases `ivec*/uvec*` já assumidos como f32/i32/u32 no código (`check.rs:2383-2386`); mistura escalar/vetor em `min/max/clamp` rejeitada (assume "não"); `distance/reflect/lerp` ausentes (`rg` não localiza builtin).
- Design lista "Integer vector overflow behavior" como aberto (design L1856); código herda semântica bruta do escalar: C `+` com UB, LLVM `add` sem `nsw` (wrap), `sdiv/srem` por zero e `shl` ≥ largura sem proteção (`vec_binop_name` `types.rs:981`) ⇒ **política indefinida** e divergente entre backends sob -O2.

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados concreto | 1 | §3 descreve nós que não existem (STALE); falta `VecSplat` enum, `MatColumn`, `MathUnary` |
| algoritmo por pass | 1 | expansão de matriz/builtins em HIR não descrita; avaliação de operandos únicos não especificada |
| exemplo trabalhado | 0 | nenhum fonte→HIR→MIR→IR |
| tabela de erros | 1 | E3001-E3004 não mapeiam p/ casos reais (swizzle, `+` lanes); faltam códigos p/ elemento inválido, operador inválido, índice |
| interfaces entre estágios | 1 | sem contrato de `matrix_cols` (mapa checker→HIR) |
| critérios de aceite | 1 | DoD 5 não testável; sem política numérica (overflow/shift/div0) |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| Índice `v[i]` sem bounds check estático nem dinâmico (C `.f[idx]`, LLVM `extractelement`) | impl-defect | P30.2.11/12 | **alta** | ty `check_index`, codegen-c/llvm `index_any` |
| `-v`, `~v`, `v == v`, `v < v`, `v % v`(float), `v & v`(float) aceitos pelo checker; C/LLVM falham ou geram IR inválida | impl-defect | P30.2.14-17 | **alta** | ty `check_binary/check_unary` |
| **Dupla/múltipla avaliação de operandos**: `length(f())` avalia `f()` 2×, `normalize(f())` 3×, `length_squared` 2×, `m * v` relowera `m` por coluna e clona `v`; math lane a lane relowera cada arg N× (`hir/lower.rs:4992-5040`, `5345-5470`, `5237-5251`) — efeitos colaterais duplicados | impl-defect | P30.2.18/20/22 | **alta (miscompila)** | hir `lower_vec_builtin`, `lower_matrix_binary`, `lower_component_math` |
| Elemento não numérico em `vec/mat` e `abs/sqrt/floor/length` sobre inteiro/outros aceitos; IR LLVM inválida e C diverge | impl-defect | P30.2.4/18/20 | **alta** | ty |
| Layout: C `struct{T f[N]}` (sem `aligned`) ≠ LLVM `<N x T>`; `size_align` com `align` não potência de 2 (`extended = align.max(align_up(total,16))`; ex. `vec<f32,12>` ⇒ extended 48 ⇒ `align_up(48,48)` = 80); `lanes as u32` trunca, `saturating_mul` + `align_up` (`value + align - 1`) estoura em `u32::MAX` | impl-defect | P30.6.5 | **alta** | ty `layout.rs:38-58, 513-535`, codegen-c `items.rs:511` |
| E3004 nunca emitido p/ swizzle; E3001/E3002 nunca p/ mismatch real; sem nenhum teste compile-fail de E3001-E3004/E0307 em vetores | test-missing / impl-defect | P30.2.10/21/23/24 | média | ty + tests/vectors |
| Fixtures `tests/vectors/*.tn` sem `.expected` (check-only); cobertura de execução só por Rust | test-missing | P30.6.8 | média | 2026-11-01 |
| Matrix/vec: sem limite superior de lanes ⇒ IR/C gigante (`vec<f32,1000000>`) | impl-defect | P30.2.5 | média | ty |
| Composição `vecN(v, s)` ausente | spec-defect/impl | P30.2.6 | baixa (diagnosticado) | hir/ty |
| `mat OP scalar` aceita `+ - %` e `s / m` | spec-defect | P30.2.25 | baixa | ty |
| Política de overflow/shift/div0 inteira vetorial indefinida (design L1856) | design-open | P30.6.8 | média | design/Fase 33 |
| Spec §3 desatualizada (nós/rvalues) | spec-defect | P30.3.1/2 | baixa | docs |
| `vec`/`mat`/`simd`/`mask` não são `Copy` na análise de ownership (`narrow_is_copy` devolvia `false`): `let a = v; let b = v;` dá E0801 apesar de P30.2.x/P31 os definirem `copy` | impl-defect | P30.2.16 | média | analyses/mir_ownership |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-30.md`: todo o banner (L8-16) e a seção "Revision" (L3-7).
- Mapa de código (regras não-OK): checker `crates/ty/src/check.rs` (`check_binary` L7597 → adicionar rejeição de operadores/elementos; `check_unary` L8302; `check_index` L13548 braço `Vector/Simd`; `lower_vector_type` L2447 → validar `elem` numérico e teto de lanes); HIR `crates/hir/src/lower.rs` (introduzir `let`-binding/temporário ao duplicar operando em `lower_vec_builtin`, `mat_vec_mul_hir`, `lower_component_math`); backends `index_any` (C `body.rs:2546`, LLVM `body.rs:4233`) → `tn_bounds_check`/`icmp`+`trap`.
- Tipos Rust existentes: `TyKind::Vector/Matrix`, `Expr::VecCtor/VecSwizzle/VecBinOp/MatCtor/MatColumn`, `Rvalue::VectorBinOp{splat:VecSplat}`, mapa `CheckResult.matrix_cols`.
- Exemplo trabalhado: `let n = normalize(f());` — fonte → HIR (3 chamadas de `f`) mostra o defeito; ideal v2 para mostrar o temporário único.
- Incógnitas: política numérica (overflow/shift/div0) para vetores inteiros; se `v == v` deve ser `mask`/`bool`/proibido; semântica de `size_of(vec3)` (12 vs 16) frente a FFI.
