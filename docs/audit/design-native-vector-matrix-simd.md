# Auditoria de design — `native-vector-matrix-simd.md` (+ roadmap)

Escopo: `docs/design/native-vector-matrix-simd.md` (63 seções, 1924 linhas) e `native-vector-matrix-simd-roadmap.md`. Cobre as fases 30, 30.5, 31, 32, 33, 34. Destinos baseados nos relatórios `docs/audit/phase-{30,30.5,31,32,33,34}.md` e em leitura direta de `docs/plans/phase-3[0-4]*.md` (citações `design §` das specs) + sondas desta sessão (somente onde indicado). Precedência: plans > design (AGENTS.md). Legenda de destino: `adotada→P..` | `superada por` | `não adotada` | `aberta`.

## 1. Mapa seção → destino

| § design | Tema | Destino | Observação / conflito |
|---|---|---|---|
| 1 | Objetivos | adotada→Fase 30 (meta) | geral |
| 2.1 | `vec<T,N>` matemático | adotada→P30.2.1/2 | OK |
| 2.2 | `mat<T,R,C>` | adotada→P30.2.1/7 | aliases `mat2-4` só quadradas f32 |
| 2.3 | `simd<T,N>` explícito | adotada→P31.2.1 | |
| 3 | vec ≠ simd | adotada→P31 (§3 cita); parcial | `reduce_*`/`shuffle` aceitam `vec` e devolvem `simd` (P31.2.13) — mistura os tipos (design §59.11) |
| 4 | Tipos escalares suportados (i8..u64, f32/f64; matrizes f32/f64) | **aberta/não aplicada** | spec 30/31 não validam elemento: `vec<string,4>`, `simd<bool,4>`, `mat<string,2,2>` aceitos (P30.2.4, P31.2.3; sonda `tn check` desta sessão confirma). Alta |
| 5 | Operadores nativos | adotada→P30.2.13; P30.2.14-17 DEVIATES | `-v`, `~v`, `v==v`, `%` float aceitos sem diagnóstico |
| 6 | Broadcast escalar | adotada→P30.2.13 | |
| 7.1-7.3 | mat×vec, mat×mat, mat×s | adotada→P30.2.22; 7.3: P30.2.25 DEVIATES | `m + 1.0` aceito |
| 8 | Swizzles | adotada→P30.2.9; E3004 não emitido (P30.2.10) | |
| 9 | Construtores | adotada→P30.2.6/7/8 | composição `vec3(xy,z)` não implementada (diagnosticada) |
| 10-12 | Funções matemáticas, de vetor, de matriz | adotada→P30.2.18-22 | sem restrição de tipo (`sqrt(ivec3)`); `inverse/determinant` aberta (§62) |
| 13-15 | HIR/IR de alto nível preservado | **superada** por expansão em HIR (P30.6.6 DEVIATES) | `mat*vec`, `dot`, `length` expandidos em `hir/lower.rs`; nenhum otimizador de §56 consome o alto nível |
| 16 | Lowering SIMD (visão) | adotada→P31 §54 / P30.5.* | |
| 17 | `vec3` 12 B memória / 16 B registro, padding não observável | PARTIAL | `layout.rs` reporta 16/16; C `struct{float f[3]}` = 12 B; LLVM `<3 x float>` = 16 B ⇒ C×LLVM divergem (P30.6.5). **Sonda**: `size_of(vec3)` = 16 nos dois backends mas memória real difere |
| 18-20 | Representação/convenção/armazenamento de matriz | adotada→P30 (§19-20), row/column via Fase 32 | `mat3`: `layout.rs` ⇒ size 80 / align 48 (não potência de 2) — **sonda** |
| 21-23 | Alinhamento: default, explícito, semântica | adotada→Fase 32 | `@align` ignorado em campo/classe/global (P32.2.8/9/11) |
| 24, 58 | Validação e diagnósticos de alinhamento | PARTIAL→P32 | E3202 nunca emitido; sem teto; `as u32` (P32.2.5/6) |
| 25-26 | Alinhamento é mínimo; não muda identidade | adotada→P32 | |
| 27-28 | Alocação alinhada; region/GC | PARTIAL→P32 | **novo (P34.L.3)**: heap de classe com campo vec passa `align 8` e LLVM carrega `<4 x float>` com align 16 ⇒ segfault no backend padrão |
| 29 | Interação com packed | aberta | packed+align sem semântica (P32.2.14) |
| 30 | `mask<N>` | adotada→P31.2.* | layout físico C(N bytes)×LLVM(bits) diverge (P31.2.12) |
| 31 | `simd_load/store` com bounds check | adotada→P31.2.15/16 | LLVM: índice `i32` variável ⇒ IR inválida (reconfirmado nesta sessão) |
| 32 | Loads SIMD alinhados explícitos | não adotada | sem `simd_load_aligned`; `align 1` sempre |
| 33 | Asserções de alinhamento unsafe | não adotada | |
| 34 | Reduções | adotada→P31/P34 (`reduce_*`) | OK |
| 35 | Shuffle/permute | adotada→P31.2.* (E3004 só em shuffle) | |
| 36 | Gather/scatter (adiado, bounds-safe, interage com access/alias/alinhamento) | adotada→Fase 34 §2/§5.4 | implementado (UNTESTED aborto); gather/scatter aceitam índice float/unsigned mal estendido (P34.2.4b/c) |
| 37 | SIMD portátil | adotada→P31 | fallback escalar/multi-registro: via LLVM; C sem vetor |
| 38 | Largura nativa (adiada) | adotada→P34.2.6 (rev 3) | tabela errada p/ AVX2 via `x86-64-v3`, AVX-512 via `cascadelake`, ignora `--target-feature` (P34 §3) |
| 39 | Auto-vetorização | PARTIAL→P34.2.1-3 | Loop Analysis presente; induction vazia; gate só LLVM |
| 40 | `read/write` + alias gateiam legalidade | **não adotada na prática** | `vectorize_legal` não consulta access/alias (P34.2.2, P34.5.4-6) apesar de §11.2 da spec |
| 41 | SIMD orientado a SoA | não adotada | sem regra em nenhuma spec |
| 42 | AoS×SoA explícito | adotada→P34.6.7 (vacuamente) | nenhuma transformação existe |
| 43 | Semântica FP / sem FMA silencioso | adotada→P33.2.9 (UNTESTED) | "estrito" é acidental (sem `-ffp-contract=off`) |
| 44 | Fast-math opt-in | adotada→P33.2.10 | C backend ignora (P33.2.14) |
| 45 | Bounds checking de lane; `v[8]` erro de compilação | **não adotada** | `v[8]` aceito; `v[i]` OOB lê lixo (C) / `poison` (LLVM) — sonda: `vec4`, `i=9` ⇒ C `4.59e-41`, LLVM `2`. P30.2.11/12, P31.2.14. Alta |
| 46-47 | Dimensões em tempo de compilação; genéricos | adotada→roadmap decisão 2 (builtin `i64` const, sem const generics gerais) | design §47 fallback via aliases; N arbitrário aceito |
| 48-49 | ABI/FFI; `@repr(C)` + SIMD | PARTIAL→P32 | `repr_c_simd_*.tn` existe; `@repr(C)` struct com `simd`/`vec` ABI não documentado; **UNVERIFIED** (fora do escopo de sondas) |
| 50 | GPU | não adotada (fora de escopo, spec 34 §2) | |
| 51 | Target features | adotada→P33 | validação sintática; AArch64 `-march` incorreto (P33.2.5) |
| 52 | Intrínsecos específicos de alvo | não adotada (fora de escopo, spec 34 §2) | |
| 53-54 | MIR/LLVM recomendados | adotada→P30.3.2 STALE | nomes reais diferem (`VectorBinOp`…) |
| 55 | Backend C: correção > SIMD | adotada→P30.5.4 | structs `f[N]`; diverge de LLVM em layout |
| 56 | Responsabilidades do otimizador | **não adotada** | folding/shuffle/dead-lane etc. delegados 100% ao clang |
| 57 | Diagnósticos `E-VEC-DIM` etc. | superada por E3001-E3004/E3201-E3203 (roadmap) | E3001/E3002/E3004 quase nunca emitidos (P30.2.10/23/24); E3203 `UNVERIFIED` |
| 59 | Invariantes de segurança (12) | ver §2 | |
| 60 | Estágios 1-8 | adotada→roadmap (fases 30-34) | estágio 8 "Advanced SIMD": masked ops ausentes |
| 61 | Decisões congeladas (27) | ver §3 | |
| 62 | Decisões abertas (17) | ver §4 | |
| 63 | Arquitetura final | informativa | |

## 2. Invariantes §59 — estado verificado

| § | Invariante | Estado | Evidência |
|---|---|---|---|
| 59.1 | Indexação de vector segura | **VIOLADA** | P30.2.12; sonda `v[i]` |
| 59.2 | Indexação SIMD segura | **VIOLADA** | P31.2.14 |
| 59.3 | gather/scatter bounds-safe | PARTIAL | aborta in-range falso p/ unsigned; float idx; `simd_load` i32 (P34.6.6) |
| 59.4 | Aligned só com alinhamento provado | satisfeita trivialmente (`align 1`) | `body.rs:3004`; UNTESTED |
| 59.5 | `@align` honrado por toda estratégia | **VIOLADA** | P32.2.8/9/11/19, P32.5.1 |
| 59.6 | Vetorização não viola `read/write` | UNVERIFIED | nenhum mecanismo próprio |
| 59.7 | Alias vem de análise provada | UNVERIFIED | nenhum `noalias` emitido |
| 59.8 | FP estrito preservado | UNTESTED | P33.2.9 |
| 59.9 | Target lowering não muda comportamento | **VIOLADA** | `native` muda o tipo (intencional, P34.2.6); `-O0`×`-O2` diferem em overflow/shift/÷0 (sondas) |
| 59.10 | Padding lanes não observáveis | PARTIAL | `size_of(vec3)=16` observável; C 12 B real |
| 59.11 | `vec` e `simd` distintos | PARTIAL | `reduce_*` aceita `vec` |
| 59.12 | ABI não enfraquece garantias do usuário | **VIOLADA** | layout não potência de 2; classe com vec segfault (P34.L.2/3) |

## 3. Decisões congeladas §61 — destino

| § | Decisão | Destino | Nota |
|---|---|---|---|
| 61.1-3 | vec/mat/simd tipos distintos | adotada→P30/P31 | |
| 61.4 | vec pode usar SIMD, sem promessa de registro | adotada | |
| 61.5 | `vec3` com exatamente 3 componentes | adotada→P30.2.1 | |
| 61.6 | Dimensões no tipo | adotada | |
| 61.7-8 | Aritmética componente a componente; mat mult | adotada→P30.2.13/22 | |
| 61.9 | `dot` explícito, não sobrecarrega `*` | adotada→P30.2.20 | |
| 61.10-11 | Broadcast; swizzles | adotada | |
| 61.12 | HIR preserva operações | **DEVIATES** (P30.6.6) | |
| 61.13 | `mask<N>` dedicado | adotada→P31 | |
| 61.14 | SIMD de largura fixa antes de nativa | adotada (ordem 31→34) | |
| 61.15-16 | Auto-vec coexiste; read/write+alias gateiam | 61.15 adotada; **61.16 não implementada** (P34.2.2) | |
| 61.17-18 | FP estrito default; fast-math opt-in | adotada→P33 | C backend não honra fast-math |
| 61.19-23 | Alinhamento default/explícito/mínimo/toda estratégia/identidade | adotada→P32 | 61.22 violada (P32 gaps) |
| 61.24 | ABI/layout separados da semântica | adotada→P32 | |
| 61.25-26 | LLVM primário; C pode usar fallback escalar | adotada | C×LLVM divergem em layout e UB |
| 61.27 | Intrínsecos de alvo separados | adotada (fora de escopo) | |

## 4. Decisões abertas §62 — ainda abertas? o código já assume?

| Decisão aberta | Estado | Código assume |
|---|---|---|
| Sintaxe genérica de `vec<T,N>` | fechada no código (`vec<T,N>`) | sim |
| `vec3`/`mat4` keyword vs alias | fechada: alias de compilador (`alias_lanes`, `check.rs:2377`) | sim |
| Layout padrão de matriz | fechada (coluna-maior; `@repr(row_major)`) | sim (P32) |
| Sintaxe row/column-major | fechada (`@repr(...)`) | sim |
| Colocação de `@align` | fechada em struct/local; campo/classe silenciosamente ignorado | **parcial**, ver P32.2.8/9 |
| Alinhamento máximo | **aberta** | sem teto: `@align(2^32)`=0 (P32.2.5) |
| Alinhamento não-potência de 2 | **aberta** | `layout.rs` **produz** alinhamentos 48/80 (P34.L.2) apesar de ser pergunta aberta |
| `@align` em classes | aberta | descartado sem diagnóstico |
| `simd<T,N>`: N arbitrário vs conjunto restrito | **aberta** (spec 31 §12) | aceita qualquer N>0 (inclui 3, 100000, 2^32+1) |
| Overflow de vetor inteiro | **aberta** | C: `+` com sinal (UB); LLVM: `add` (wrap) ⇒ divergência `-O2` |
| Saturating SIMD | **fechada pela Fase 34** | `saturating_add/sub` (sem validação de tipo) |
| Sintaxe/garantias de fast-math | fechada: `@fast_math` em função, sem args (P33.2.11) | sim; blocos MISSING |
| Literais vetoriais em compile time | aberta | não existe |
| Abstração de largura nativa | fechada (P34, rev 3) | `native` ⇒ lanes por CPU/triple |
| API gather/scatter | fechada (`gather(xs,idx)`, `scatter(xs,idx,v)`) | sim |
| ABI/layout GPU | aberta | fora de escopo |
| Organização de intrínsecos de alvo | aberta | fora de escopo |
| `inverse`/`determinant` | aberta | não existem |

## 5. Conflitos e lacunas design × specs × código

| # | Conflito | Fontes | Classe |
|---|---|---|---|
| C1 | Design §45 "`v[8]` é erro de compilação"; spec 30 §2/§5.7 repete; código aceita e lê fora do limite | design §45, P30.2.11/12 | impl-defect (alta) |
| C2 | Design §59.5/§61.22 "toda estratégia honra `@align`" vs `@align` descartado em campo/classe/global e em instâncias genéricas | P32 | impl-defect (alta) |
| C3 | Design §40/§61.16 "`read/write` + alias gateiam" vs spec 34 §11.2 vs código: veredicto sem access/alias | P34.2.2 | impl-defect + plan-defect (spec 34 banner "conservative") |
| C4 | Design §36 "gather/scatter adiado" × spec 34 §11.4 "adiados" × implementação presente: consistente em ordem, mas a spec não atualizou §11.4 | spec 34 §11.4 | spec-defect (baixa) |
| C5 | Design §17 "memória possivelmente 12 B" × `size_of(vec3)=16` × C real 12 B | layout vs C | impl-defect/spec-open |
| C6 | Design §43 "sem FMA silencioso" × C backend sem `-ffp-contract=off` | P33.2.9 | test-missing/impl |
| C7 | Roadmap: "phase document wins" — mas nenhuma spec 30–34 define política de overflow/shift/÷0, que o design deixa aberta (§62) e que quebra a invariante O0≡O2 (spec 34 §6.5) | P34.6.5 | design-open (alta) |
| C8 | Design §4: matrizes "initially f32/f64" × código aceita qualquer elemento | P30.2.4 | impl-defect |
| C9 | Design §57 nomes `E-VEC-DIM`… × roadmap E3001+ × código emite E0301/E0206 em vez de E3001/E3004 | P30.2.10/23/24 | spec-defect/impl |
| C10 | Roadmap decisão 2 "General const generics not required" vs Fase 47/54 (const generics gerais existem) | roadmap vs P47/P54 | STALE |
| C11 | Spec 34 §2 lista masked memory ops; design §31/§36 não os define; banner omite | P34.2.5 | plan-defect |

## 6. Visão consolidada G6 (30–34) — contagem de gaps altos por origem
| Fase | Gaps de severidade alta (resumo) |
|---|---|
| 30 | índice `v[i]` sem bounds/estático; operadores inválidos aceitos; dupla avaliação de operandos; elemento não numérico; layout/`as u32` |
| 31 | `simd != simd` float (`one` vs `une`); índice `i32` em `simd_load/store`; unários inválidos; indexação lane |
| 32 | `@align` ignorado (genéricos, campo, classe, global); stride LLVM; `attr_align as u32`; layout |
| 33 | FP estrito acidental; C ignora `@fast_math`; triple/datalayout |
| 34 | classe com campo vec ⇒ segfault LLVM; `layout.rs` não potência de 2; sem teto de lanes (OOM do compilador); `saturating_*`/gather aceitam float; O0≢O2 por UB |

## 7. Não auditado
§§13-15 (HIR/IR) além dos relatórios da Fase 30; §§48-49 (ABI/FFI execução); §27-28 (regiões/GC com `@align` em execução); §41 (SoA); §50, §52 (fora de escopo). Nenhum design foi reescrito.
