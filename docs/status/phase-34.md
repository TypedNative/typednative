# Phase 34 — Auto-Vectorization & Advanced SIMD — estado de implementação
> Spec: [`phase-34-autovec-advanced-simd.md`](../plans/phase-34-autovec-advanced-simd.md) · Revision 12 (frozen) · Auditoria: [`docs/audit/phase-34.md`](../audit/phase-34.md) (2026-10-11)


Optimization follow-up is centralized in [Phase57](../plans/phase-57-compiler-optimizations.md)
and its [implementation/evidence/work queue](phase-57.md). This status pointer
moves no normative rule or diagnostic and changes no experiment default.

## 1. Estado

Classe (do banner): **Partial**.

- Revision12,2026-11-28: bounded read-only effects, successful-read-to-store check reuse and exact nontrapping float helper loop permission implemented/verified/measured. Store writes invalidate all later facts; unsigned read/store normalization fixed. Original origin/range/dependence and dynamic guards remain. Cache bcev2/dlv4. Final2404/2404 gate and2310/2310 experimental corpus; ledger OPEN3/DRIFT0/REGRESSION0/ok210. Large static helpers1.563–3.648x and dynamic helpers1.775–4.028x, all8blocks. rw/views O2 linked text identical; short/overlap and compile-cost losses retained, bounds/dynamic stay opt-in. Delivery: [effects-bounds-loops-delivery.md](effects-bounds-loops-delivery.md).

- Revision11,2026-11-28: caller-proven0/1 private scalar routing implemented,
  verified/measured. Final-MIR must-facts cover constants/copies and the
  matching n<=1/n<2 branch edges; calls/mutation/unknown predecessor facts and
  exposed/indirect origins reject routing. Original symbols/guards and unknown,
  larger or indirect calls are unchanged. No universal timing cutoff, noalias or
  raw-storage proof is inferred. Cache dlv3; original checked MIR in private copy.
  Delivery: [dynamic-call-context-delivery.md](dynamic-call-context-delivery.md).

- Revision10,2026-11-28: `@experimental_opt(dynamic_loop, owner_return_slots)`
  selects existing bounded optimizations by function/method definition. Owner
  slots select callers; global environment1/0 overrides select all/none. Cache
  identities distinguish disabled/selected/global. `@group_attr` expands normal
  attributes, retains existing validation/reflection and canonical formatting;
  E3211/E3212 reject malformed/misplaced requests/groups. Native test elision
  cannot erase these syntax errors, including imported modules. Manual03 updated.
  Bounded optimization safety, ABI and default unannotated behavior are unchanged.
  Delivery: [experimental-attributes-delivery.md](experimental-attributes-delivery.md).


- Rev9 (2026-11-28): bounded default-off `TN_EXPERIMENTAL_DYNAMIC_LOOPS=1`
  adds separate guarded LLVM x86_64 executable copies for f32/f64 Slice
  parameters and a stable unit-stride usize count. Pure length/overflow/range
  guards protect reused physical headers and scalar control storage; original
  unknown loops remain Skip and retain checked scalar fallback. Source MIR is
  immutably borrowed and identity/generation checked. Address/place/access
  exposures, calls, reductions, resources and other profiles remain excluded.
  Native functional/trap/cache/profile/header/multi-loop and actual vector IR
  regressions pass; initial424 nextest2370/2370 and final853 enabled corpus2302/2302
  pass. Final853 full nextest2370/2371 has one unchanged load-sensitive C
  process test failure (entire binary replay2/2pass); no clean final full-suite
  pass is claimed.
  Stock768-sample comparison improves larger disjoint loops but consistently
  regresses empty/singleton/overlap controls, so no default promotion. See
  [dynamic-slice-loops-delivery.md](dynamic-slice-loops-delivery.md).

- A34-15 (2026-11-26, corrigido): the typed gate declines reductions without
  order/trap proof, including invariant-step non-control accumulators. A
  preheader initializer no longer proves a current-iteration definition.
  The original cancellation probe now prints **3 at both O0 and O2**, replacing
  3/6; f32/f64, intermediate copies, signed zero, Inf/NaN and GC/no-GC have
  native regressions. Explicit SIMD reductions are a separate existing API.
- Implemented under existing rev-8 rules: `mir_loops::memory::prove` certifies
  fresh unexposed fixed f32 arrays/direct whole-array borrows, stable singleton
  roots from `view_roots`, zero-based unit-stride control, proven fixed limits
  and same-index injective writes. Disjoint roots, read/read overlap and
  pointwise read/write are admitted; shifted/scattered accesses, unknown dynamic
  views, checked element arithmetic and effects remain closed. All three driver
  paths use the same typed query; generic conjunction is preserved. Actual
  optimized vector fmul/fadd and complete results/tails have regression tests.
  No ABI, allocator or noalias/parallel_accesses change; dynamic versioning was added later only by the opt-in rev9 family above.

- Further implementation, 2026-11-26: internal overflow-safe SIMD load/store
  range guards keep their original evaluation positions and bounds diagnostics.
  The memory certificate also covers f64, integer copies, nonzero unit-stride
  starts, guarded runtime bounds, and direct SliceRange/Tail views of fresh
  builtin owning arrays or fixed arrays. Exact constructor identity and offsets
  are distinct from loan roots. Bound/counter exposure, mutation and indirect place-backed definitions invalidate
  facts. Unknown library factories/projections and unconditional dynamic Slice parameter verdicts
  remain closed; no fresh payload contract is inferred from their type or mode.
  Native field/tail/negative tests and all full corrected-pin gates pass
  (2301 workspace and 2294 directive tests). Evidence and bounded scope:
  [optimization-1-4-delivery.md](optimization-1-4-delivery.md).

The following audit bullets are the historical snapshot; the current bounded
gate and native tests above supersede its induction/query/differential claims.

- Entregue: `analyses::mir_loops` (loops naturais, preheader, exits), `vectorize_legal` conservador, `--emit-loops`, gate `!llvm.loop` no latch (LLVM), `reduce_*`, `widen/narrow`, `saturating_add/sub`, `gather/scatter`, `native` lanes (rev 3).
- Divergências: induction sempre vazia em MIR real; `LoopInfo`/`InductionVar`/`Verdict` e assinaturas de §3/§4 diferem do código (STALE/DEVIATES); gate só no loop vectorizer do LLVM (C e SLP sem gate); `native_simd_lanes` ignora `--target-feature` e tem tabela incompleta.
- Pendente: masked memory ops ausentes e fora do banner; sem consulta a access/alias/escape/storage; sem diferencial O0 × O2 nem testes `.tn` de autovec; half/bfloat16 DEFERRED (disposição na rev 4).
- Alta: classe com campo vec/mat quebra o backend LLVM; layout vec3/mat3 não potência de 2; sem teto de lanes; saturating/gather aceitam tipos inválidos; O0 ≢ O2 em overflow inteiro.
- Decisão do usuário: ESPEC VENCE; nenhuma regra normativa foi alterada na conversão para v2.

**Contestação do banner (auditoria):** "no transformation is applied without a Vectorize verdict" (rev 2) é falsa em parte: o gate cobre só o loop vectorizer do LLVM, não o backend C nem o SLP (P34.4.3); "Pending: half/bfloat16" como única pendência é falsa por omissão (masked memory ops ausentes, P34.2.5); `induction` do Loop Analysis é efetivamente vazia em MIR real (P34.2.1). A classe do banner (Partial) foi mantida; a spec não foi corrigida.

## 2. Achados da auditoria

<!-- rc:begin (generated by scripts/audit_consolidate.py) -->

**Causas-raiz** (de `docs/ledger/ROOT_CAUSES.md`; mapa em `docs/ledger/rc_map.tsv`):

| RC | Causa | Gaps desta fase |
|---|---|---|
| RC-03 | Operador aceito para tipos sem semântica | A34-04 |
| RC-10 | Semântica de inteiro indefinida | A34-07, A34-15 |
| RC-11 | Aritmética de layout | A34-01, A34-02, A34-03, A34-14 |
| RC-13 | SIMD | A34-13, A34-05 |
| RC-26 | Backend rejeita ou emite IR inválida para entrada válida | A34-08 |
| — | sem causa-raiz atribuida | A34-06, A34-09, A34-11, A34-12, A34-10 |

<!-- rc:end -->

- Veredictos: OK 4, PARTIAL 12, DEVIATES 8, MISSING 7, UNTESTED 8, STALE 2, DEFERRED 4, UNVERIFIED 4 (total 49 regras; mais 3 verificações de layout em §3).
- Banner (verificação, §3 da auditoria):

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

#### P34.2.6 detalhe — `native_simd_lanes` (`link/lib.rs:205-250`), sonda `--emit-llvm` com `simd<f32,native>`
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

- Contestação do banner: "no transformation is applied without a Vectorize verdict" (rev 2) é falsa em parte: o gate cobre só o loop vectorizer do LLVM, não o backend C nem o SLP (P34.4.3); "Pending: half/bfloat16" como única pendência é falsa por omissão (masked memory ops ausentes, P34.2.5); `induction` do Loop Analysis é efetivamente vazia em MIR real (P34.2.1). A classe do banner (Partial) foi mantida; a spec não foi corrigida.
- Nota (spec): as "Notas de revisão (normativas)" na spec preservam a disposição da rev 4 (half/bfloat16: dono, dependência, gatilho) e a regra de escala de `native` da rev 3, por não constarem do corpo; o texto original completo está em §7 e §8.

- Gaps (docs/ledger/GAPS.md; severidade alta primeiro):
  - **A34-01** (alta, impl-defect) — Classe com campo `vec`/`mat`/`simd` ⇒ segfault no backend LLVM padrão (alloc align 8, load vetorial align ABI 16; `size` do `layout.rs` ≠ struct LLVM) — regras: P34.L.3; dono: codegen-llvm (`types.rs`, classe) + ty `layout.rs`
  - **A34-02** (alta, impl-defect) — `layout.rs`: `mat3`/`vec<f32,12>` ⇒ size 80 / align 48 (não potência de 2); `lanes as u32` trunca; C `sizeof` ≠ `size_of` ≠ LLVM — regras: P34.L.1/2; dono: ty `layout.rs`
  - **A34-03** (alta, impl-defect) — Sem teto de lanes: `simd<i32,4294967297>` aborta o compilador (OOM no backend C); `100000` trava clang — regras: P34.L.1; dono: ty `lower_vector_type`
  - **A34-04** (alta, impl-defect) — `saturating_add/sub` e índice de `gather/scatter` aceitam tipos inválidos (float/bool/str); LLVM gera módulo quebrado (E0803), C devolve valor — regras: P34.2.7, P34.2.4b; dono: ty `check.rs:12430,7855`
  - **A34-05** (alta, spec-defect) — Gate do vetorizador ignorado no backend C e no SLP; "nenhuma transformação sem veredicto" falso — regras: P34.4.3, P34.6.1; dono: codegen-c, driver
  - **A34-07** (alta, design-open) — O0 ≢ O2: overflow inteiro (C `int` com sinal UB × LLVM wrap), shift ≥ largura, `/0`, `MIN/-1`; sem diferencial — regras: P34.5.11, P34.6.5; dono: design §62 + Fase 33/30
  - **A34-13** (alta, impl-defect) — `simd_load/store` com índice `i32` variável ⇒ IR inválida (reconfirmado; Fase 31) — regras: P34.6.6; dono: codegen-llvm `body.rs:2979`
  - **A34-06** (media, impl-defect) - **CORRIGIDO 2026-10-30** - `rvalue_is_effect` exaustivo (stores, atomics, escape, alocacao), `recurrences` (inducao na forma do lowering + reducoes) e `has_unproven_carried_dependence`; probes `vec`/`carry` = `Skip`, `pure`/reducao = `Vectorize` - regras: P34.2.1/2, P34.5.4-8; dono: analyses
  - **A34-08** (média, impl-defect) — `sext` em índice unsigned (u8/u16/u32) em gather/scatter ⇒ aborto falso no LLVM; C difere — regras: P34.2.4c; dono: codegen-llvm `body.rs:~3013`
  - **A34-09** (média, impl-defect) — `native_simd_lanes`: ignora `--target-feature`; AVX-512 antigos (cascadelake, x86-64-v4) ⇒ 4; cannonlake ⇒ 8; `native` ⇒ 8 presumido — regras: P34.2.6; dono: link
  - **A34-11** (média, plan-defect) — Masked memory ops: em escopo, ausente do banner — regras: P34.2.5; dono: spec 34
  - **A34-12** (média, test-missing) — Sem testes `.tn` de autovec, aliasing, O0×O2, aborto de gather, `-O2` com FP — regras: P34.5.11, P34.9.*; dono: tests
  - **A34-10** (baixa, spec-defect) — W3401/E3401 nunca emitidos; Skip sem motivo; `--emit-loops` não por `Skip{reason}` — regras: P34.3.3, §2 diag.; dono: analyses/driver

## 3. Regras

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P34.2.1 | PARTIAL | `analyze_body` + `recurrences`; inducao detectada em MIR real (`induction [3]`); strides/trip counts ausentes | — |
| P34.2.2 | DEVIATES | veredicto conservador de fato (efeitos + carry nao-recorrente), mas nao consulta as 4 analises | — |
| P34.2.3 | PARTIAL | `loop_md` L184: `llvm.loop.vectorize.enable i1 true/false` no latch; `link/lib.rs:337 build_llvm -O{n}` — só loop vectorizer, só backend LLVM, só no latch; SLP não gateado (`enable=false` não o desliga); backend C sem gate (ver P34.4.3). Vetorização efetiva **UNVERIFIED** (teste só olha metadata) | — |
| P34.2.4 | UNTESTED | `check.rs:7855/7879`; LLVM `body.rs:2999+` `tn_bounds_check` por lane; C `__i` + `tn_bounds_check` — sonda: `gather(xs, simd(4,0,2,7))` aborta nos 2 backends; só testes in-range (`simd_gather_scatter`). Ver P34.2.4b-d | — |
| P34.2.4b | MISSING | `check.rs:7855-7878`: `Simd(_, n)` sem checar elemento — sonda `gather(xs, simd(1.0,0.0,2.0,1.0))`: C aceita e roda (=20); LLVM `sext double to i64` ⇒ E0803 de clang. **Aceito pelo checker, falha tardia / diverge** | — |
| P34.2.4c | DEVIATES | `body.rs:~3013 sext {idx_elem_ty} to i64` sempre `sext` — sonda `u8`: `sext i8` ⇒ índice 200 vira -56 ⇒ aborto falso (C usa `(int64_t)` ⇒ ok: **C×LLVM diferem**) | — |
| P34.2.4d | UNVERIFIED | sonda: duplicados ⇒ "último vence" (24) nos dois backends — não especificado; sem teste | — |
| P34.2.5 | MISSING | `rg masked_load\|mask_load` vazio; resolve não tem builtin — **omitido do banner** (que só lista `half/bfloat16` como pendente) e sem decisão §12. Forma-fonte inexistente (erro de nome), logo não silencioso | — |
| P34.2.6 | PARTIAL | `ty/check.rs:2342 lane_count`; `link/lib.rs:205`; `native_simd_width` L7106 — tabela incompleta/errada: ver tabela P34.2.6 | — |
| P34.2.7 | PARTIAL | `check.rs:12430`; LLVM `llvm.{s,u}{add,sub}.sat`; `simd_saturating` L7782; sonda i32/u8/i64/u64 coincidem C=LLVM — **sem checagem de tipo do operando**: `saturating_add(1.5,2.5)` e `saturating_add(true,false)` aceitos; LLVM emite `@llvm.uadd.sat.i0`/`.f` ⇒ "Broken module" (E0803), C devolve `4`/`true` | — |
| P34.2.8 | OK | `check.rs:12460 convert_elem`; `simd_widen_narrow` L7760 (i32→i64, f64→f32, escalar e simd) — semântica de `narrow` inteiro fora de faixa não especificada (truncar? saturar?) — não testada | — |
| P34.2.9 | DEFERRED | sonda `f16/bf16/bfloat16/half` ⇒ E0202 "cannot find type" — diagnóstico existe (nome desconhecido). Afirmação do banner sobre `__extendhfsf2`/`_Float16` não verificável: não há forma-fonte | — |
| P34.2.10 | UNTESTED | `body.rs:3004 load ..., align 1` (SimdLoad sempre `align 1`; não existe load alinhado); `rg simd_load_aligned` vazio — trivialmente satisfeito; sem teste "codegen-check aligned vs unaligned" (§8) | — |
| P34.2.11 | UNTESTED | `enable i1 true` não relaxa FP; `fast` só por `@fast_math` (Fase 33 `body.rs:current_fast`) — nenhum teste de redução FP com `-O2` estrita; C backend ignora `@fast_math` (P33.2.14) | — |
| P34.3.1 | DEVIATES | `mir_loops.rs:33`: `induction: Vec`, sem `trip_count`, `body: Vec` | — |
| P34.3.2 | DEVIATES | `mir_loops.rs:46`: só `local` | — |
| P34.3.3 | DEVIATES | `mir_loops.rs:52`: unit variants — `--emit-loops` imprime `Skip` sem motivo (§12 "expor remarks") | — |
| P34.4.1 | STALE | real: `analyze(&Mir) -> Loops`, `analyze_body` — nome/forma | — |
| P34.4.2 | STALE | real `(body, loop_info)` — idem P34.2.2 | — |
| P34.4.3 | DEVIATES | `pipeline.rs:1284` passa `gating` a ambos os backends, mas `codegen-c` nunca o lê; `link/lib.rs:284 build_c` passa `-O{n}` direto ao clang — sob `--backend c -O2` o vetorizador do clang roda sem gate; sob LLVM, loops com vários latches só marcam um (`gating` L153 `find` primeiro latch; MIR atual funde `continue` num latch único — sonda `l2.tn` — mas não é invariante) | — |
| P34.4.4 | UNVERIFIED | nada no pass; confia no vetorizador do LLVM — sem `noalias` emitido pelo compilador a partir de `read/write`; sem teste | — |
| P34.4.5 | UNTESTED | idem P34.2.11 | — |
| P34.5.1 | OK | `mir_loops.rs:dominators` L226 (conjuntos iterativos, O(n²)); `detects_a_simple_loop` — funcional; não é árvore | — |
| P34.5.2 | PARTIAL | `natural_loop` + `recurrences`; sem PHIs/`loop_carried` | — |
| P34.5.3 | PARTIAL | exits: `analyze_body` L96; trip count MISSING | — |
| P34.5.4 | MISSING | `rg "access\|alias" mir_loops.rs` só em `ReadAccess/WriteAccess` marcados como não-efeito | — |
| P34.5.5 | PARTIAL | dependencia carregada detectada por dominancia; so inducao/reducao exemptas | — |
| P34.5.6 | MISSING | — | — |
| P34.5.7 | MISSING | veredicto ignora tipos | — |
| P34.5.8 | OK | `rvalue_is_effect` exaustivo: stores/atomics/escape/alocacao sao efeito (`indexed_store_scatter_and_atomics_are_effects`) | — |
| P34.5.9 | UNTESTED | ver P34.2.4 | — |
| P34.5.10 | OK | `check.rs:2342`; `pipeline.rs:775` antes de `check_configured`; `native_simd_width` | — |
| P34.5.11 | MISSING | `rg "O0.*O2"` em `driver/tests`: vazio; `tn test` não roda `-O2` — e **violado hoje**: sonda `5/0`, `i32::MIN / -1`, `1 << 33` dão trap em `-O0` e lixo diferente em `-O2` (C e LLVM) | — |
| P34.6.1 | PARTIAL | gate nunca libera com efeito/carry nao provado; SLP e backend C fora | — |
| P34.6.2 | UNTESTED | P34.2.10 | — |
| P34.6.3 | UNVERIFIED | P34.4.4 | — |
| P34.6.4 | UNTESTED | P34.2.11 | — |
| P34.6.5 | DEVIATES | P34.5.11: int overflow em C (`l0 + 1`, `int32_t` com sinal ⇒ UB; LLVM `add` sem `nsw`), shift ≥ largura, `/0`, `MIN/-1` — política indefinida (design §62 "Integer vector overflow behavior" aberta) | — |
| P34.6.6 | PARTIAL | P34.2.4c (aborto falso), e `v[i]` / `simd_load` com `i32` variável quebram no LLVM (P31.2.14/15, reconfirmado: `simd_load(ys, k, 4)` ⇒ `'%t15' defined with type 'i32' but expected 'i64'`) | — |
| P34.6.7 | UNTESTED | nenhuma transformação existe — vacuamente verdadeira | — |
| P34.9.1 | PARTIAL | 4 unit tests; induction só em MIR sintético | — |
| P34.9.2 | UNVERIFIED | sem teste de aliasing; depende do LLVM | — |
| P34.9.3 | MISSING | P34.5.11 | — |
| P34.9.4 | PARTIAL | P34.2.4b/c, P34.2.7 | — |
| P34.11.2 | PARTIAL | stores/atomics/escapes bloqueiam; alias nao libera | — |
| P34.12.1 | DEFERRED | só `--emit-loops` (sem motivo, sem `W3401`) | — |
| P34.12.2 | DEFERRED | `check.rs:2342`: `bits / elem_bits` ⇒ sempre potência de 2 quando `native`, mas `simd<T,N>` explícito aceita qualquer N (inclui 3, 100000) — código assume resposta (qualquer N) | — |
| P34.12.3 | DEFERRED | P34.2.9 | — |

Verificações adicionais de layout (auditoria §1, segunda tabela):

| ID | Veredicto | Código | Teste |
|---|---|---|---|
| P34.L.1 | CONFIRMED (impl-defect) | `layout.rs:40,47-48,54`: `lanes.max(1) as u32` (i64→u32 trunca; `4294967297` ⇒ 1); idem `enum_field_size_align` L516-532; `saturating_mul` satura em `u32::MAX` — sonda `simd<i32,4294967297>`: backend C **aborta o próprio compilador** (`memory allocation of 21731737600 bytes failed`), LLVM ⇒ E0803 `size too large for vector`; `simd<i32,100000>` trava clang >100 s. **Sem teto de lanes** | — |
| P34.L.2 | CONFIRMED (impl-defect, alta) | `layout.rs:42-43`: `extended = align.max(align_up(total,16))` não é potência de 2 e `align_up` usa máscara (`value+a-1 & !(a-1)`) — sonda `size_of`/`align_of`: `mat3` ⇒ **80 / 48**, `vec<f32,12>` ⇒ **80 / 48**, struct `{i8, mat3, i8}` ⇒ 144/48, `vec3` ⇒ 16/16. Memória real: C `float[3][3]` = 36 B; LLVM `[3 x <3 x float>]` = 48 B | — |
| P34.L.3 | DEVIATES (impl-defect, **alta**, miscompila/segfault) | sonda `class Particle { id: i32, pos: vec4 }`, `Particle(1, vec4(…))` ⇒ LLVM `exit 139` (segfault); C imprime `2`. IR: `@tn_alloc_desc(i64 40, i64 8, …)` + `store <4 x float> …, ptr %t8` sem `align` (ABI 16) ⇒ `movaps` desalinhado. Idem `class Box{ m: mat3, k: i32 }` — backend **padrão** é LLVM; o tamanho 40 vem do `layout.rs`, que não bate com o `%tn_c115` do LLVM | — |

## 4. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| W3401 | §7 loop não vetorizado | **nunca** (`rg W3401 crates` vazio) | — | declarado e nunca emitido |
| E3401 | §7 ICE de análise | **nunca** | — | declarado e nunca emitido |
| E3003 "invalid native width resolution" | §7 | `native` nunca falha (`lane_count` L2342 `.max(1)`); E3003 emitido p/ outros fins (`check.rs:2398-2465, 7742, 7762, 7855+`) | só `tests/vectors/*bad*` p/ repr | ORPHAN-semântico: o código existe com outro significado; largura nativa inválida não é detectável |
| E3003 (gather/scatter args, widen/narrow) | (não na spec) | `check.rs:7871, 7896, 7905, 12480` | nenhum `//~ ERROR` | órfão na spec; sem teste |
| E0803 (clang tardio) | — | `link` | — | caminho real p/ `saturating_add(float)` e `gather(float idx)` |

## 5. Mapa de implementação (informativo)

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


## 6. Incrementos

_(a spec não define incrementos I1…In para esta fase)_

## 7. Movido da spec

### Banner — Implementation status (cabeçalho original)

~~~~text
> **Implementation status:** Partial — a new Loop Analysis
> (`analyses::mir_loops`) recovers natural loops from the MIR CFG (header,
> body, exits, preheader, best-effort induction variables) and
> `vectorize_legal` gives a conservative verdict (a loop is eligible only if it
> has no effectful statements; access markers/storage bookkeeping are ignored).
> `--emit-loops` prints the analysis. LLVM's loop/SLP vectorizers run via the
> `-O2` path wired in Phase 33, and are now **gated** by the verdict
> (`!llvm.loop` metadata). Advanced SIMD so far: `reduce_add`,
> `reduce_min`, `reduce_max`, `reduce_and`, `reduce_or`, element
> `widen`/`narrow` conversions, saturating integer `saturating_add`/
> `saturating_sub` (`llvm.{s,u}{add,sub}.sat` in LLVM; runtime helpers in C),
> and bounds-checked `gather`/`scatter`. Native SIMD width is implemented
> (rev 3). Pending: half/bfloat16, which is **deferred with a recorded
> disposition (rev 4)**: **owner** Phase 34 (with Phase 33 for the
> target-feature interaction); **dependency** a software-emulation strategy
> (`i16` storage plus generated conversion/arithmetic helpers) or a target/
> toolchain that links the soft-float compiler-rt builtins (`__extendhfsf2`,
> `__addhf3`, `__truncsfhf2`, …); **trigger** that strategy or the §12
> feature-guard decision. LLVM `half`/`bfloat` lowering and the C backend's
> `_Float16` both fail today with undefined builtins, so no half/bfloat16
> source form is accepted as supported (there is no accepted-but-unsupported
> path to diagnose). The §2 in-scope listing vs. this deferred status is a
> recorded source conflict; no strategy is invented here.
~~~~

## 8. Histórico de revisões

### Banner — Revision (cabeçalho original)

~~~~text
> **Revision:** 4 (frozen) — rev 4 records the half/bfloat16 deferral explicitly
> as owner + dependency + trigger (G09 disposition; no strategy invented).
> rev 2 records that the LLVM loop/SLP vectorizers
> are gated from the `mir_loops` verdict: every latch branch carries
> `!llvm.loop` metadata with `llvm.loop.vectorize.enable = i1 true|false`, so no
> transformation is applied without a `Vectorize` verdict (design §5.3). rev 3
> implements **native SIMD width**: `simd<T, native>` / `vec<T, native>` resolve
> `native` to a concrete lane count derived from the target CPU/triple (4 for
> SSE/NEON, 8 for AVX2, 16 for AVX-512), scaled by the element size (so
> `simd<f64, native>` is half the `f32` lane count). The width is passed into
> `ty::check_configured` from the driver (`native_simd_lanes`); `native` is no
> longer treated as an unknown `const` by resolution. Pending: half/bfloat16.
~~~~
