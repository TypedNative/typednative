# Auditoria — Phase 34 Auto-Vectorization & Advanced SIMD

## 0. Cabeçalho
- spec: `docs/plans/phase-34-autovec-advanced-simd.md`, Revision 4 (frozen). Banner: "Partial — a new Loop Analysis (`analyses::mir_loops`) recovers natural loops from the MIR CFG (header, body, exits, preheader, best-effort induction variables) and `vectorize_legal` gives a conservative verdict ..."
- designs: `docs/design/native-vector-matrix-simd.md` §36, §38, §39, §40, §42, §43, §59.4-8, §61.14-16 (+ roadmap).
- código verificado (esta sessão):
  - `crates/analyses/src/mir_loops.rs`: `analyze_body` L73, `vectorize_legal` L131, `gating` L145, `stmt_is_effect` L167, `rvalue_is_effect` L198, `induction_vars` L285; unit tests L373-445 (4).
  - `crates/driver/src/pipeline.rs`: `--emit-loops` L1066, `gating` L1284, `native_simd_lanes` L775; `crates/driver/src/cli.rs:252`.
  - `crates/codegen-llvm/src/body.rs`: `loop_md` L184, `emit_term` L953-975 (`!llvm.loop` só no latch), `Rvalue::SimdLoad` L2979, `Gather` L2999+.
  - `crates/codegen-c/src`: **nenhum** uso de `loop_gating` (campo declarado em `lib.rs:30`, nunca lido); `rg "clang loop|vectorize"` vazio.
  - `crates/ty/src/check.rs`: `lane_count` L2342 (`native`), `check_simd_builtin` gather L7855 / scatter L7879, `saturating_*` L12430, `widen/narrow` L12460; `crates/link/src/lib.rs:205 native_simd_lanes`.
  - `crates/ty/src/layout.rs:38-57, 513-532` (layout de vec/mat/simd).
- testes: Rust `crates/driver/tests/codegen.rs`: `loop_vectorization_metadata` L7270, `native_simd_width` L7106, `simd_bit_reduce` L7727, `simd_widen_narrow` L7760, `simd_saturating` L7782, `simd_gather_scatter` L7806; unit `mir_loops` (4); `.tn`: `tests/vectors/{gather_scatter,saturating,simd_convert,simd}.tn` (sem `.expected`: check-only pelo runner). **Nenhum** `.tn` de autovec, nenhum diferencial O0×O2, nenhum teste de `W3401/E3401`.
- Sondas executadas (fontes no scratchpad, não no repo) com `target/debug/tn.exe`; resultados citados como "sonda".

## 1. Inventário de regras

| ID | Regra | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P34.2.1 | Loop Analysis: loops, preheaders, exits, induction, strides, trip counts | §2, §3, §5.1 | PARTIAL | `mir_loops.rs:analyze_body` (header/body/exits/preheader) e `recurrences` (inducao via `%tmp = Add(%i,1); %i = %tmp` e reducoes); probes `--emit-loops` mostram `induction [3]`/`induction [0]` onde antes era `[]` | strides e trip counts continuam ausentes |
| P34.2.2 | Query de legalidade via access/alias/escape/storage | §2, §4, §5.2, design §40 | DEVIATES | `vectorize_legal(body, loop)` agora e **conservador de fato**: nenhum efeito de memoria/atomico/escape e nenhuma dependencia carregada nao-recorrente | ainda nao consulta as 4 analises; assinatura != spec (§4) |
| P34.2.3 | Rodar Loop+SLP vectorizer ao `-O` configurado; gate pelo veredicto | §2, §5.3 | PARTIAL | `loop_md` L184: `llvm.loop.vectorize.enable i1 true/false` no latch; `link/lib.rs:337 build_llvm -O{n}` | só loop vectorizer, só backend LLVM, só no latch; SLP não gateado (`enable=false` não o desliga); backend C sem gate (ver P34.4.3). Vetorização efetiva **UNVERIFIED** (teste só olha metadata) |
| P34.2.4 | gather/scatter bounds-safe | §2, §5.4, §6.6, design §36 | UNTESTED | `check.rs:7855/7879`; LLVM `body.rs:2999+` `tn_bounds_check` por lane; C `__i` + `tn_bounds_check` | sonda: `gather(xs, simd(4,0,2,7))` aborta nos 2 backends; só testes in-range (`simd_gather_scatter`). Ver P34.2.4b-d |
| P34.2.4b | Índice de gather/scatter deve ser inteiro | (implícito) | MISSING | `check.rs:7855-7878`: `Simd(_, n)` sem checar elemento | sonda `gather(xs, simd(1.0,0.0,2.0,1.0))`: C aceita e roda (=20); LLVM `sext double to i64` ⇒ E0803 de clang. **Aceito pelo checker, falha tardia / diverge** |
| P34.2.4c | Índice unsigned estendido corretamente | (implícito) | DEVIATES | `body.rs:~3013 sext {idx_elem_ty} to i64` sempre `sext` | sonda `u8`: `sext i8` ⇒ índice 200 vira -56 ⇒ aborto falso (C usa `(int64_t)` ⇒ ok: **C×LLVM diferem**) |
| P34.2.4d | Semântica de `scatter` com índices duplicados / `gather` de elemento não-escalar | design §36 (aberto) | UNVERIFIED | sonda: duplicados ⇒ "último vence" (24) nos dois backends | não especificado; sem teste |
| P34.2.5 | Masked memory operations | §2 | MISSING | `rg masked_load\|mask_load` vazio; resolve não tem builtin | **omitido do banner** (que só lista `half/bfloat16` como pendente) e sem decisão §12. Forma-fonte inexistente (erro de nome), logo não silencioso |
| P34.2.6 | `simd<T,native>` / `vec<T,native>` com largura do alvo | §2, §5.4, design §38 | PARTIAL | `ty/check.rs:2342 lane_count`; `link/lib.rs:205`; `native_simd_width` L7106 | tabela incompleta/errada: ver tabela P34.2.6 |
| P34.2.7 | Aritmética saturante | §2 | PARTIAL | `check.rs:12430`; LLVM `llvm.{s,u}{add,sub}.sat`; `simd_saturating` L7782; sonda i32/u8/i64/u64 coincidem C=LLVM | **sem checagem de tipo do operando**: `saturating_add(1.5,2.5)` e `saturating_add(true,false)` aceitos; LLVM emite `@llvm.uadd.sat.i0`/`.f` ⇒ "Broken module" (E0803), C devolve `4`/`true` |
| P34.2.8 | widen/narrow | §2 | OK | `check.rs:12460 convert_elem`; `simd_widen_narrow` L7760 (i32→i64, f64→f32, escalar e simd) | semântica de `narrow` inteiro fora de faixa não especificada (truncar? saturar?) — não testada |
| P34.2.9 | half / bfloat16 | §2 | DEFERRED | sonda `f16/bf16/bfloat16/half` ⇒ E0202 "cannot find type" | diagnóstico existe (nome desconhecido). Afirmação do banner sobre `__extendhfsf2`/`_Float16` não verificável: não há forma-fonte |
| P34.2.10 | Acessos alinhados só com alinhamento provado | §2, §4, §6.2, design §59.4 | UNTESTED | `body.rs:3004 load ..., align 1` (SimdLoad sempre `align 1`; não existe load alinhado); `rg simd_load_aligned` vazio | trivialmente satisfeito; sem teste "codegen-check aligned vs unaligned" (§8) |
| P34.2.11 | Interação com FP estrito/@fast_math | §2, §6.4, design §59.8 | UNTESTED | `enable i1 true` não relaxa FP; `fast` só por `@fast_math` (Fase 33 `body.rs:current_fast`) | nenhum teste de redução FP com `-O2` estrita; C backend ignora `@fast_math` (P33.2.14) |
| P34.3.1 | `LoopInfo{header,preheader,body,exits,induction:Option,trip_count}` | §3 | DEVIATES | `mir_loops.rs:33`: `induction: Vec`, sem `trip_count`, `body: Vec` | |
| P34.3.2 | `InductionVar{local,init,stride,bound}` | §3 | DEVIATES | `mir_loops.rs:46`: só `local` | |
| P34.3.3 | `Verdict = Vectorize{width} \| Skip{reason}` | §3 | DEVIATES | `mir_loops.rs:52`: unit variants | `--emit-loops` imprime `Skip` sem motivo (§12 "expor remarks") |
| P34.4.1 | `analyze_loops(mir) -> Vec<LoopInfo>` | §4 | STALE | real: `analyze(&Mir) -> Loops`, `analyze_body` | nome/forma |
| P34.4.2 | `vectorize_legal(loop, access, alias, escape, storage)` | §4 | STALE | real `(body, loop_info)` | idem P34.2.2 |
| P34.4.3 | Nenhuma transformação sem veredicto `Vectorize` | §4, §6.1, design §59.6-7 | DEVIATES | `pipeline.rs:1284` passa `gating` a ambos os backends, mas `codegen-c` nunca o lê; `link/lib.rs:284 build_c` passa `-O{n}` direto ao clang | sob `--backend c -O2` o vetorizador do clang roda sem gate; sob LLVM, loops com vários latches só marcam um (`gating` L153 `find` primeiro latch; MIR atual funde `continue` num latch único — sonda `l2.tn` — mas não é invariante) |
| P34.4.4 | Nunca viola `read`/`write` e alias | §4, §6.3 | UNVERIFIED | nada no pass; confia no vetorizador do LLVM | sem `noalias` emitido pelo compilador a partir de `read/write`; sem teste |
| P34.4.5 | FP estrito preservado | §4, §6.4 | UNTESTED | idem P34.2.11 | |
| P34.5.1 | Dominadores sobre o CFG; header domina corpo | §5.1.1 | OK | `mir_loops.rs:dominators` L226 (conjuntos iterativos, O(n²)); `detects_a_simple_loop` | funcional; não é árvore |
| P34.5.2 | Loops naturais + preheaders + classificar induction (PHIs/`loop_carried`) | §5.1.2 | PARTIAL | `natural_loop`; `recurrences` reconhece a forma real do lowering e reducoes | sem PHIs em MIR; `loop_carried` nao e consultado |
| P34.5.3 | Exits e trip counts estáticos | §5.1.3 | PARTIAL | exits: `analyze_body` L96; trip count MISSING | |
| P34.5.4 | Coletar acessos (AbstractLoc) via access analysis | §5.2.1 | MISSING | `rg "access\|alias" mir_loops.rs` só em `ReadAccess/WriteAccess` marcados como não-efeito | |
| P34.5.5 | Consultar alias p/ dependencia loop-carried | §5.2.2 | PARTIAL | sem alias, a dependencia carregada e detectada por dominancia (`has_unproven_carried_dependence`): so indução e reducao sao exemptas; probe `a[i]=a[i-1]+1` agora da `Skip` e `vectorize.enable false` | ainda nao consulta alias para provar **ausencia** de sobreposicao em stores (conservador: escreveu = Skip) |
| P34.5.6 | Escape/storage: bases distintas provadas ⇒ vetorizar; desconhecido ⇒ Skip | §5.2.3 | MISSING | — | |
| P34.5.7 | FP no loop ⇒ exigir estrito-legal ou `@fast_math` | §5.2.4 | MISSING | veredicto ignora tipos | |
| P34.5.8 | O veredicto nao classifica como efeito stores/atomics reais | §4 (legalidade) | OK | `rvalue_is_effect` e exaustivo: `IndexSet`, `Scatter`, `SimdStore`, `RawWrite`, `PtrWrite`, `MemCopy`, `Atomic`, `CriticalSection`, `ColumnPush`, `Relocate`, `DropRange`, `AddressOf`/`PlaceAddr`, `ColumnAlloc`, `IndexAddr`, `EnvAddr`, `ParallelFor`/`ParallelSlot` sao efeito | teste `indexed_store_scatter_and_atomics_are_effects`; qualquer `Rvalue` novo quebra a compilacao ate ser classificado |
| P34.5.9 | Gather/scatter: lowering escalar sempre com bounds check | §5.4 | UNTESTED | ver P34.2.4 | |
| P34.5.10 | `native` resolvido na lowering de tipos (identidade concreta) | §5.4, §10 | OK | `check.rs:2342`; `pipeline.rs:775` antes de `check_configured`; `native_simd_width` | |
| P34.5.11 | Diferencial O0×O2 verde no run-pass | §5.3, §8, §9.3 | MISSING | `rg "O0.*O2"` em `driver/tests`: vazio; `tn test` não roda `-O2` | e **violado hoje**: sonda `5/0`, `i32::MIN / -1`, `1 << 33` dão trap em `-O0` e lixo diferente em `-O2` (C e LLVM) |
| P34.6.1 | Invariante 1 (sem vetorizacao sem prova) | §6 | PARTIAL | o gate nunca diz `Vectorize` para loop com efeito/carry nao provado; o SLP e o backend C ainda ficam fora (P34.4.3) | — |
| P34.6.2 | Invariante 2 (alinhado só com prova) | §6 | UNTESTED | P34.2.10 | |
| P34.6.3 | Invariante 3 (read/write e alias) | §6 | UNVERIFIED | P34.4.4 | |
| P34.6.4 | Invariante 4 (FP estrito) | §6 | UNTESTED | P34.2.11 | |
| P34.6.5 | Invariante 5 (O0 ≡ O2) | §6 | DEVIATES | P34.5.11: int overflow em C (`l0 + 1`, `int32_t` com sinal ⇒ UB; LLVM `add` sem `nsw`), shift ≥ largura, `/0`, `MIN/-1` | política indefinida (design §62 "Integer vector overflow behavior" aberta) |
| P34.6.6 | Invariante 6 (gather/scatter bounds-safe) | §6 | PARTIAL | P34.2.4c (aborto falso), e `v[i]` / `simd_load` com `i32` variável quebram no LLVM (P31.2.14/15, reconfirmado: `simd_load(ys, k, 4)` ⇒ `'%t15' defined with type 'i32' but expected 'i64'`) | |
| P34.6.7 | Invariante 7 (AoS→SoA nunca silencioso) | §6, design §42 | UNTESTED | nenhuma transformação existe | vacuamente verdadeira |
| P34.9.1 | DoD 1: Loop Analysis existe e é testada | §9 | PARTIAL | 4 unit tests; induction só em MIR sintético | |
| P34.9.2 | DoD 2: aliasing deixado escalar e correto | §9 | UNVERIFIED | sem teste de aliasing; depende do LLVM | |
| P34.9.3 | DoD 3: O0×O2 verde | §9 | MISSING | P34.5.11 | |
| P34.9.4 | DoD 4: subset SIMD documentado funciona nos 2 backends | §9 | PARTIAL | P34.2.4b/c, P34.2.7 | |
| P34.11.2 | `read/write` e alias gateiam legalidade | §11.2 | PARTIAL | stores/atomics/escapes bloqueiam e cargas carregadas sao detectadas (P34.5.5/P34.5.8) | alias nao e consultado para **liberar**; toda escrita continua `Skip` |
| P34.12.1 | Aberto: expor veredicto (remarks) | §12 | DEFERRED | só `--emit-loops` (sem motivo, sem `W3401`) | |
| P34.12.2 | Aberto: abstração de largura nativa / larguras não-potência de 2 | §12 | DEFERRED | `check.rs:2342`: `bits / elem_bits` ⇒ sempre potência de 2 quando `native`, mas `simd<T,N>` explícito aceita qualquer N (inclui 3, 100000) | código assume resposta (qualquer N) |
| P34.12.3 | Aberto: feature guard p/ half/bfloat16 | §12 | DEFERRED | P34.2.9 | |

### Verificação da pergunta de layout (lanes `as u32`, ver fases 30/32)
| ID | Regra | Veredicto | Evidência | Nota |
|---|---|---|---|---|
| P34.L.1 | Lanes de vec/mat/simd truncam como em `array_size_align` | CONFIRMED (impl-defect) | `layout.rs:40,47-48,54`: `lanes.max(1) as u32` (i64→u32 trunca; `4294967297` ⇒ 1); idem `enum_field_size_align` L516-532; `saturating_mul` satura em `u32::MAX` | sonda `simd<i32,4294967297>`: backend C **aborta o próprio compilador** (`memory allocation of 21731737600 bytes failed`), LLVM ⇒ E0803 `size too large for vector`; `simd<i32,100000>` trava clang >100 s. **Sem teto de lanes** |
| P34.L.2 | Alinhamento de vec/mat/simd é potência de 2 | CONFIRMED (impl-defect, alta) | `layout.rs:42-43`: `extended = align.max(align_up(total,16))` não é potência de 2 e `align_up` usa máscara (`value+a-1 & !(a-1)`) | sonda `size_of`/`align_of`: `mat3` ⇒ **80 / 48**, `vec<f32,12>` ⇒ **80 / 48**, struct `{i8, mat3, i8}` ⇒ 144/48, `vec3` ⇒ 16/16. Memória real: C `float[3][3]` = 36 B; LLVM `[3 x <3 x float>]` = 48 B |
| P34.L.3 | **Novo**: classe (heap) com campo vec/mat executa no backend LLVM | DEVIATES (impl-defect, **alta**, miscompila/segfault) | sonda `class Particle { id: i32, pos: vec4 }`, `Particle(1, vec4(…))` ⇒ LLVM `exit 139` (segfault); C imprime `2`. IR: `@tn_alloc_desc(i64 40, i64 8, …)` + `store <4 x float> …, ptr %t8` sem `align` (ABI 16) ⇒ `movaps` desalinhado. Idem `class Box{ m: mat3, k: i32 }` | backend **padrão** é LLVM; o tamanho 40 vem do `layout.rs`, que não bate com o `%tn_c115` do LLVM |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| W3401 | §7 loop não vetorizado | **nunca** (`rg W3401 crates` vazio) | — | declarado e nunca emitido |
| E3401 | §7 ICE de análise | **nunca** | — | declarado e nunca emitido |
| E3003 "invalid native width resolution" | §7 | `native` nunca falha (`lane_count` L2342 `.max(1)`); E3003 emitido p/ outros fins (`check.rs:2398-2465, 7742, 7762, 7855+`) | só `tests/vectors/*bad*` p/ repr | ORPHAN-semântico: o código existe com outro significado; largura nativa inválida não é detectável |
| E3003 (gather/scatter args, widen/narrow) | (não na spec) | `check.rs:7871, 7896, 7905, 12480` | nenhum `//~ ERROR` | órfão na spec; sem teste |
| E0803 (clang tardio) | — | `link` | — | caminho real p/ `saturating_add(float)` e `gather(float idx)` |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Loop Analysis recupera loops naturais (header, body, exits, preheader, best-effort induction)" | verdadeira exceto induction (efetivamente vazia em MIR real) | P34.2.1 |
| "`vectorize_legal` conservative (no effectful statements)" | parcial: "efeito" omite stores/atomics/parallel (P34.5.8); doc-comment "never miscompiles" é verdade só porque o LLVM revalida | `mir_loops.rs:127-130` |
| "`--emit-loops` prints the analysis" | verdadeira | `pipeline.rs:1066` |
| "LLVM's loop/SLP vectorizers run via -O2 ... now gated by the verdict" (rev 2: "no transformation is applied without a Vectorize verdict") | falsa em parte: gate só LLVM-loop-vectorizer; C backend e SLP sem gate | P34.4.3 |
| "reduce_add/min/max/and/or" | verdadeira | `check.rs:7732`; `simd_bit_reduce` |
| "widen/narrow" | verdadeira | `simd_widen_narrow` |
| "saturating_add/sub (llvm.{s,u}{add,sub}.sat; runtime helpers in C)" | verdadeira para inteiros; sem validação de tipo | P34.2.7 |
| "bounds-checked gather/scatter" | verdadeira (in-range testado; aborto não testado) | sonda |
| "Native SIMD width (rev 3): 4 SSE/NEON, 8 AVX2, 16 AVX-512, scaled by element size; passed into `check_configured`" | verdadeira p/ escala e passagem; **tabela incompleta** (P34.2.6) | `link/lib.rs:205`, `pipeline.rs:775` |
| "`native` no longer treated as unknown const by resolution" | verdadeira | `check.rs:2342` |
| "half/bfloat16 deferred ... no source form accepted" | verdadeira (E0202); afirmações sobre builtins não verificáveis | sonda `h1.tn` |
| "Pending: half/bfloat16" (única pendência) | falsa por omissão: masked memory ops (§2) ausentes e não listados | P34.2.5 |

### P34.2.6 detalhe — `native_simd_lanes` (`link/lib.rs:205-250`), sonda `--emit-llvm` com `simd<f32,native>`
| Entrada | Resultado | Esperado |
|---|---|---|
| (sem flags, x86-64) | 4 | 4 |
| `--target-cpu=native` | 8 ("assumed AVX2", sem sondar o host) | depende do host |
| `--target-cpu=x86-64-v3` (AVX2) | **4** | 8 |
| `--target-cpu=cascadelake` (AVX-512) | **4** | 16 |
| `--target-cpu=cannonlake` (AVX-512) | **8** (casa `"cannonlake"` na lista AVX2) | 16 |
| `--target-cpu=sapphirerapids` | 16 | 16 |
| `--target-feature=+avx2` / `+avx512f` | **4** (features nunca consultadas; `pipeline.rs:773` comenta) | 8 / 16 |
| `--target-cpu=znver3` | 8 | 8 |
| aarch64 triple | 4 | 4 |
Efeito: `simd<f32,native>` é **tipo concreto dependente da flag**; mudar `--target-feature` não muda o tipo, mudar `--target-cpu` muda; bibliotecas compiladas com CPUs diferentes têm assinaturas públicas distintas (interação com Fase 53 não verificada).

## 4. Design ↔ spec
- **Lacunas de spec** (design afirma, spec 34 não cobre): §36 interação gather/scatter × Access/Alias/alinhamento/capacidades do alvo (spec só diz "bounds-safe"); §41 SoA-oriented SIMD (sem regra); §42 AoS×SoA explícito (só invariante 7); §43 reassociação/FMA em vetorização (spec §5.2.4 só menciona); §56 responsabilidades do otimizador; §59.9-12 (target lowering não muda comportamento; padding lanes; ABI não enfraquece garantias); §62 "Integer vector overflow behavior" e "arbitrary N vs restricted set" — a spec não decide e o código assume "qualquer N, overflow indefinido".
- **Spec × design**: spec §11.4 "gather/scatter deferred until the core SIMD model is stable" vs. implementados (ok, ordem respeitada); design §38 "deferred" vs. rev 3 implementa — consistente com roadmap; spec §2 lista masked ops, design §36/§31 não os exige.
- **Código assume resposta em decisões abertas**: N arbitrário (§12.2), API `gather(xs, idx)`/`scatter(xs, idx, v)` (§12.3, índice = `simd<int,N>`), remarks só via `--emit-loops`.

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `LoopInfo`/`Verdict` não correspondem ao código; induction/trip_count não definidos operacionalmente |
| algoritmo por pass | 1 | §5.2 sem definição de "efeito"/dependência loop-carried; sem como mapear `AbstractLoc` ↔ `body`; `-O1` vetoriza? |
| exemplo trabalhado | 0 | nenhum fonte→MIR→verdict→IR |
| tabela de erros | 1 | W3401 sem gatilho; E3401 sem condição; E3003 "native width" sem caso |
| interfaces | 1 | assinaturas §4 inexistentes; contrato com backend C não dito |
| critérios | 1 | DoD 3 sem política numérica (UB) ⇒ "O0 ≡ O2" não é decidível |

## 6. Gaps candidatos
| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| Classe com campo `vec`/`mat`/`simd` ⇒ segfault no backend LLVM padrão (alloc align 8, load vetorial align ABI 16; `size` do `layout.rs` ≠ struct LLVM) | impl-defect | P34.L.3 | **alta** (aceita e miscompila) | codegen-llvm (`types.rs`, classe) + ty `layout.rs` |
| `layout.rs`: `mat3`/`vec<f32,12>` ⇒ size 80 / align 48 (não potência de 2); `lanes as u32` trunca; C `sizeof` ≠ `size_of` ≠ LLVM | impl-defect | P34.L.1/2 | **alta** | ty `layout.rs` |
| Sem teto de lanes: `simd<i32,4294967297>` aborta o compilador (OOM no backend C); `100000` trava clang | impl-defect | P34.L.1 | **alta** | ty `lower_vector_type` |
| `saturating_add/sub` e índice de `gather/scatter` aceitam tipos inválidos (float/bool/str); LLVM gera módulo quebrado (E0803), C devolve valor | impl-defect | P34.2.7, P34.2.4b | **alta** (checker aceita) | ty `check.rs:12430,7855` |
| Gate do vetorizador ignorado no backend C e no SLP; "nenhuma transformação sem veredicto" falso | impl-defect/spec-defect | P34.4.3, P34.6.1 | média-alta | codegen-c, driver |
| (**fechado**, A34-06) O veredicto era vazio (tratava `index_set`/`scatter`/atomics/escape como `Vectorize` e nunca detectava indução). `rvalue_is_effect` e agora exaustivo e conservador, `recurrences` reconhece a forma real do lowering e reducoes, e `has_unproven_carried_dependence` bloqueia qualquer carry nao-recorrente. Probes: `vec` (store) `Skip` + `enable false`; `carry` (`a[i]=a[i-1]+1`) `Skip`; `pure`/reducao `Vectorize` com indução detectada | impl-defect | P34.2.1/2, P34.5.4-8 | média | analyses |
| O0 ≢ O2: overflow inteiro (C `int` com sinal UB × LLVM wrap), shift ≥ largura, `/0`, `MIN/-1`; sem diferencial | design-open/impl | P34.5.11, P34.6.5 | **alta** | design §62 + Fase 33/30 |
| `sext` em índice unsigned (u8/u16/u32) em gather/scatter ⇒ aborto falso no LLVM; C difere | impl-defect | P34.2.4c | **alta** | codegen-llvm `body.rs:~3013` |
| `native_simd_lanes`: ignora `--target-feature`; AVX-512 antigos (cascadelake, x86-64-v4) ⇒ 4; cannonlake ⇒ 8; `native` ⇒ 8 presumido | impl-defect | P34.2.6 | média (tipo observável) | link |
| W3401/E3401 nunca emitidos; Skip sem motivo; `--emit-loops` não por `Skip{reason}` | spec-defect/impl | P34.3.3, §2 diag. | baixa | analyses/driver |
| Masked memory ops: em escopo, ausente do banner | plan-defect | P34.2.5 | média (spec/banner mentem por omissão) | spec 34 |
| Sem testes `.tn` de autovec, aliasing, O0<->O2, aborto de gather, `-O2` com FP | test-missing | P34.5.11, P34.9.* | média | 2026-11-01 |
| `simd_load/store` com índice `i32` variável ⇒ IR inválida (reconfirmado; Fase 31) | impl-defect | P34.6.6 | **alta** | codegen-llvm `body.rs:2979` |
| Classe com campo de **instância genérica** (`class Holder { a: Array<i32> }`) ⇒ o backend LLVM **sub-aloca**: `@tn_desc_classN = { i64 8, i64 8, … }` e `tn_alloc_desc(i64 8, i64 8, …)` para um `%tn_cN = type { ptr, %tn_sM_0 }` de 40 bytes, porque `size_of_ty` de uma **instância** de struct devolve 0 enquanto `ty::size_of`/`size_of<Array<i32>>()` dão 40; o C usa `sizeof(tn_cN)` e está correto. Efeito: heap overflow no objeto da classe e varredura GC curta (o descritor também alimenta o trace). Reprodução: `--emit-llvm` do programa acima mostra os dois literais `8`; ambos os backends imprimem `11` (o C por acerto do alocador) | impl-defect | P34.6.5 (C×LLVM), P34.L.1 | **alta** (aceita e miscompila) | codegen-llvm (`size_of_ty` de uma instância) + ty `layout.rs` |

### Achado executavel adicional (2026-11-26)

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| G15 A34-15: reducao f32 estrita e marcada Vectorize por `mir_loops`; com clang 22.1.0, `llvm.loop.vectorize.enable=true` transforma a soma em acumuladores vetoriais e reordena as adicoes sem fast_math. `[1e20f,1,-1e20f,3]` repetido duas vezes imprime 3 em O0 e 6 em O2, confirmado no compilador original e sem alteracao do IR. `-ffp-contract=off` e `-force-ordered-reductions` nao impediram a reproducao. Sonda `probes/A34-15.tn`, run-llvm -O2; bloqueador antes de ampliar o gate para reducoes FP | impl-defect | P33.2.9, P34.4.5, P34.5.7, P34.5.11 | **alta** | analyses/mir_loops (legality/gating) e codegen LLVM (metadata contract) |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-34.md`: o banner inteiro (L3-43: notas rev 2/3/4, status Partial, disposição half/bfloat16).
- Mapa de código (regras não-OK):

| Estágio | Local atual | A criar / mudar |
|---|---|---|
| Análise de loops | `analyses::mir_loops::{analyze,analyze_body,induction_vars}` | induction por padrão `%t = Add(i,k); i = %t` (rastrear cópia); `stride`, `bound`, `trip_count` (campos hoje inexistentes) |
| Legalidade | `vectorize_legal(body, &LoopInfo) -> Verdict{Vectorize,Skip}` | `Skip{reason}`; entradas `access/alias/escape/storage`; ampliar `rvalue_is_effect` com `IndexSet/Scatter/RawWrite/PtrWrite/MemCopy/Atomic/CriticalSection/ColumnPush/ParallelFor` |
| Gate | `gating()` → `HashMap<(DefId, BlockId), bool>` só no LLVM `emit_term` | backend C: `#pragma clang loop vectorize(enable\|disable)` ou documentar; SLP `-fno-slp-vectorize` quando nenhum loop `Vectorize` |
| Largura nativa | `link::native_simd_lanes(cpu, triple)`, `ty::check_configured(.., native_lanes_f32, ..)` | consultar `--target-feature`; tabela completa por CPU (x86-64-v3/v4, cascadelake, cooperlake, knl…) ou sondar o host p/ `native` |
| Layout | `ty::layout::size_align`, `enum_field_size_align` | alinhamento potência de 2 (`next_power_of_two`), `u64` p/ lanes, teto de lanes em `lower_vector_type` |
| Saturating/gather checks | `check.rs:12430`, `7855`, `7879` | exigir `Int/Uint` (ou `Simd` deles); `zext` p/ unsigned em `body.rs` Gather/Scatter |
- Tipos existentes: `LoopInfo`, `InductionVar`, `Verdict`, `Loops`, `FnLoops`, `mir::{Stmt,Rvalue,BlockId}`, `codegen_llvm::BackendInputs.loop_gating`, `TyKind::{Vector,Simd,Mask,Matrix}`.
- Exemplo trabalhado sugerido: `function add(a: Slice<i32>, b: Slice<i32>, write out: Slice<i32>, n: i32) { for i in 0..n { out[i] = a[i] + b[i]; } }` ⇒ `--emit-mir` (Len/Lt/AccessRef/Index/Add/`index_set`/`Add(%5,1)`) ⇒ `--emit-loops` (`Vectorize`) ⇒ `br label %bb1, !llvm.loop !10` + `!10010 = !{!"llvm.loop.vectorize.enable", i1 true}` (verificado nesta sessão).
- Incógnitas (spikes): (1) vetorização efetiva sob `-O2` (compilar o `.ll` e inspecionar `<N x i32>`); (2) `-O1` com `enable=true` vetoriza?; (3) `noalias` por `read/write` → como expor ao LLVM; (4) política de overflow/shift/div0 para igualar C e LLVM (`-fwrapv`/`nsw` ou `unsigned` ops); (5) layout físico único de vec3/mat3 (12 vs 16 B) para C e LLVM.
- Nota semântica: `for i in lo..hi` liga o **índice** (decisão registrada em CHANGELOG), logo `for i in 1..n` itera i=0..n-2; isto afeta a leitura de exemplos de autovec que assumem a semântica habitual.

## Não auditado
`--emit-loops` com loops aninhados/`loop {}`; `@fast_math` + vetorização (execução); aliasing real entre fatias (sem `noalias`); comportamento de `widen/narrow` com valores fora de faixa; `-O1`; `tn test` com `.expected` p/ fixtures de `tests/vectors` (check-only).
