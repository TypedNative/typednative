# Auditoria — Phase 31 Explicit SIMD & Masks

## 0. Cabeçalho
- spec: `docs/plans/phase-31-explicit-simd.md`, Revision 1 (frozen). Banner: "Done — `simd<T,N>`/`mask<N>` types, the `simd(...)` constructor, lane-wise `+ - * /`, comparisons producing `mask<N>`, `select`/`any`/`all`/`none`, lane indexing, reductions, compile-time `shuffle`, and bounds-checked `simd_load`/`simd_store` are implemented on both backends."
- designs: `docs/design/native-vector-matrix-simd.md` §§3, 28-37, 53-54, 59-61 (ver `design-native-vector-matrix-simd.md`).
- código verificado:
  - `crates/ty/src/check.rs`: tipos `simd`/`mask` L2396-2442, `check_simd_builtin` L7681-7925, `check_simd_binop` L7912, `check_simd_compare` L7936, `check_binary` L7597, `check_unary` L8302, `check_index` braço Simd L13622.
  - `crates/hir/src/lower.rs`: `lower_simd_builtin` L5105-5215 (`SimdSelect/MaskTest/VecReduceAdd/SimdReduce/SimdLoad/SimdStore`), Binary L3005-3040.
  - `crates/mir/src/lower.rs:2136-2200`; `crates/mir/src/data.rs` (`Rvalue::SimdCompare/SimdSelect/SimdReduce/MaskTest/SimdLoad/SimdStore`).
  - `crates/codegen-c/src/body.rs:1482-1640`; `crates/codegen-llvm/src/body.rs:882-903 emit_simd_store, 2454-2640, 2979-3045, 3426-3458`, `types.rs:944-975 cmp_predicate`.
  - `crates/runtime-c/src/lib.rs:679 tn_bounds_check_range`.
- testes: `tests/vectors/{simd,repr_c_simd_ok}.tn` (check-only, sem `.expected`); Rust `crates/driver/tests/codegen.rs`: `simd_ops` L4812, `llvm_integer_simd_reductions_use_intrinsics` L4836, `llvm_float_minmax_intrinsics_match_c_backend` L4898, `simd_shuffle_load_store` L4970, `simd_bit_reduce` L7727. **Nenhum** teste compile-fail E3001/E3003/E3004 de simd; **nenhum** runtime-fail de `simd_load/store`.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P31.2.1 | `TyKind::Simd(elem,lanes)` / `Mask(lanes)` | §2/§3 | OK | `check.rs:2396-2442`; `simd_ops` | |
| P31.2.2 | Lanes > 0 (E3003) | §4/§7 | UNTESTED | `check.rs:2410-2415, 2434-2439` | sem teste; sem teto superior (ver §6) |
| P31.2.3 | Elemento de `simd` é escalar numérico | §12 (aberta) | MISSING | `check.rs:2403` `lower_type` sem validação; `simd<string,4>`, `simd<bool,4>` aceitos | decisão aberta §12; código assume "qualquer tipo" |
| P31.2.4 | `simd(...)` ctor lane-wise de escalares | §2 (banner: deviation) | DEVIATES (documentado) | `check.rs:7694-7711`: infere elemento; literal float ⇒ `f64` (`default_numeric`) | `simd(1.0,2.0,3.0,4.0)` é `simd<f64,4>`; anotação `simd<f32,4>` não propaga ⇒ E0301 |
| P31.2.5 | Aritmética `+ - * /` lane a lane; lanes iguais | §2/§5.1 | OK | `check.rs:7912-7925`; `simd_ops` | |
| P31.2.6 | Unário `-` lane a lane | §2 | DEVIATES | `check.rs:8302 check_unary` devolve `t`; `hir/lower.rs:3087 Expr::Unary` (sem ramo simd); C `(-lN)` sobre struct; LLVM `sub <N x T> 0, v` (`codegen-llvm/body.rs:4203-4208`) | Aceito, falha em backend (C: erro cc; LLVM int: IR inválida). Sem teste. **Alta** |
| P31.2.7 | `simd OP escalar` | (não especificado) | MISSING | `check.rs:7912` só (Simd,Simd); cai em `expect(l,r)` ⇒ E0301 | diagnosticado |
| P31.2.8 | `& \| ^ << >>` e `%` em simd | (implícito §3 "bitwise") | PARTIAL | `check.rs:7632 expect(l,r); l`; `7612` Rem; `body.rs:vec_binop_name` | float `& ^ << >>`, `%` float ⇒ IR inválida/erro cc; sem checagem de elemento. **Alta** |
| P31.2.9 | Comparações `== != < <= > >=` ⇒ `mask<N>` | §2/§4 | PARTIAL | `check.rs:7936-7950`; LLVM `body.rs:2454-2470`; `tests/vectors/simd.tn` | **`!=` em float**: LLVM `cmp_predicate` ⇒ `one` (`types.rs:953`), C `!=` ⇒ `une` ⇒ `NaN != NaN` diverge (**miscompila/diferencial**) — o escalar já corrigiu p/ `une` (`body.rs:4107-4116`) mas o caminho vetorial não |
| P31.2.10 | `select(mask,a,b)` tipado: `mask<N> × simd<T,N> × simd<T,N>` | §4 | MISSING | `check.rs:7714-7722`: `_m = check_expr(args[0])` **descartado**; só `expect(a,b)` | `select(5, a, b)`, `select(mask<8>, simd<4>,simd<4>)`, `select(m, 1, 2)` aceitos; C `.f[i]` em escalar ⇒ erro cc. **Alta** |
| P31.2.11 | `any/all/none` consomem `mask<N>` | §4 | MISSING | `check.rs:7724-7731`: não valida o tipo do argumento | `any(5)` aceito; C gera `()` (lanes=0, `body.rs:1553-1565`) inválido, LLVM devolve `false` ⇒ divergência. **Alta** |
| P31.2.12 | `mask` só produzido por comparação | §4 | PARTIAL | `mask<N>` pode ser anotado como tipo de variável (`check.rs:2420`) mas nenhum construtor; `&`/`|` em masks aceitos (`check_binary` L7632; HIR `Expr::Binary` L3044 pois `l_simd` é false para Mask) | C: `&` sobre struct ⇒ erro cc; LLVM `and <N x i1>` válido ⇒ divergência. Spec §3 `SimdBinOp ty is Simd or Mask (bitwise)` |
| P31.2.13 | `simd`/`mask` nunca convertem implicitamente p/ `vec/mat` | §4 | OK | `unify` por `TyKind` distinto; `check_simd_binop`/`check_vector_binop` separados | exceção: `shuffle` aceita `Vector` e devolve `Simd` (`check.rs:7816-7853`) |
| P31.2.14 | Indexação de lane `s[i]` segura (estática ou `tn_bounds_check`) | §2/§5.5 | MISSING | `check.rs:13622-13628` sem checagem; C `codegen-c/body.rs:2548-2556` `.f[idx]`; LLVM `body.rs:4233-4247` `extractelement` | OOB ⇒ UB/poison. Spec §5.5 "lane access guarded by static bounds or tn_bounds_check". **Alta** |
| P31.2.15 | `simd_load` com bounds check | §2/§4/§9.3 | PARTIAL | C `body.rs:1568-1585`: `tn_bounds_check_range(idx, n, len)`; LLVM `body.rs:2979-3001` | **LLVM**: `idx` entra como `i64 {idx}` sem `sext` (`body.rs:2991`), mas o checker exige `i32` (`check.rs:7752-7753`): índice variável `i32` ⇒ IR com tipo errado. Os testes só usam literais (`simd_load(xs, 1, 4)`). Alta (UNVERIFIED execução) |
| P31.2.16 | `simd_store` com bounds check | §2/§9.3 | PARTIAL | idem: `emit_simd_store` `body.rs:882-903` (mesmo defeito de tipo do índice); C `body.rs:1587-1602` | sem teste de aborto |
| P31.2.17 | Assinatura `simd_load<T,N>(slice,index)` | §2 | DEVIATES (documentado) | `check.rs:7742-7776`: `(slice, idx, N-literal)`; N deve ser literal inteiro | banner declara |
| P31.2.18 | `simd_load`: `index` cobre N lanes do tipo T do slice | §4 | PARTIAL | `check.rs:7757-7778` elemento = elemento do slice, qualquer tipo | sem restrição de tipo escalar |
| P31.2.19 | `shuffle(v, const_indices)`; índice ∈ [0,lanes) E3004 | §2/§7 | OK | `check.rs:7819-7853`; `simd_shuffle_load_store` | sem teste compile-fail E3004; lista vazia `[]` ⇒ `simd<T,0>` (sem E3003) |
| P31.2.20 | `shuffle` lowering `shufflevector` | §5.5 | OK | `body.rs:2214-2240` (`VectorSwizzle`) | lanes de resultado ≠ de entrada OK |
| P31.2.21 | `reduce_add/min/max` ⇒ elemento | §2/§4 | OK | `check.rs:7733-7748`; `hir/lower.rs:5139-5160`; LLVM `body.rs:2484-2620`, `2318-2358`; `simd_ops`, `llvm_*` | `reduce_add` float: cadeia ordenada em ambos |
| P31.2.22 | `reduce_and/reduce_or` (inteiros) | §2/§12 | PARTIAL | `check.rs:7733` aceita qualquer elemento; LLVM float `and`/`or` ⇒ IR inválida; `simd_bit_reduce` L7727 | sem rejeição de float |
| P31.2.23 | `any/all/none` LLVM via redução `or/and` | §5.5 | DEVIATES (menor) | `body.rs:3426-3458`: cadeia de `extractelement`+`and/or` (não `llvm.vector.reduce`) | semântica igual |
| P31.2.24 | `simd`/`mask` `copy` | §2 | UNVERIFIED | não confirmei `is_copy` p/ Simd/Mask | |
| P31.3.1 | Nós HIR/MIR `SimdCtor/SimdBinOp/SimdShuffle/Stmt::SimdStore` | §3 | STALE | reais: `VecCtor`, `VecBinOp`, `VecSwizzle`, `VecReduceAdd`, `SimdReduce`, `SimdCompare`, `SimdSelect`, `MaskTest`, `SimdLoad`, `Rvalue::SimdStore` (`hir/data.rs`, `mir/data.rs`, `mir/lower.rs:2136-2410`) | Spec descreve nomes que não existem |
| P31.5.4 | Legalização de `N` > registrador (multi-reg/escalar) | §5.4/§8 | UNVERIFIED | LLVM legaliza `<N x T>` sozinho; não há teste `simd<f32,8>` em alvo de 4 lanes | confiança no backend; sem lowering próprio |
| P31.6.1 | Lanes distintos nunca unificam | §6.1 | OK | `check_simd_binop` L7918 | |
| P31.6.3 | load/store nunca leem lanes de padding | §6.3 | UNVERIFIED | C copia lane a lane; LLVM `load <N x T> align 1` | |
| P31.6.6 | C×LLVM concordam | §6.6 | PARTIAL | `check_both` nos testes listados | divergências: `!=` NaN, mask `&`, `any(int)`, unary neg |
| P31.7.1 | E-bounds ⇒ aborto em runtime | §7/§8 | UNTESTED | `runtime-c/src/lib.rs:679` aborta; sem fixture `runtime-fail` | |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3003 | §7 lane count inválido | `check.rs:2398-2439` (simd/mask), 7742, 7762, 7772, 7800, 7819, 7870, 7896, 7907, 12477 | nenhum | UNTESTED; código sobrecarregado (reduce não-simd, gather, widen) |
| E3004 | §7 shuffle lane inválido | `check.rs:7834, 7847` | nenhum | UNTESTED |
| E3001 | §7 elemento/lanes incompatíveis | **não emitido** p/ simd; `check_simd_binop` usa `mismatch` ⇒ E0301 | nenhum | declarado e nunca emitido |
| E0307 | §7 aridade built-in | `arity_err` L7686 | nenhum | UNTESTED |
| E-bounds | §7 | runtime `tn_bounds_check_range` | nenhum | UNTESTED |
| E0301 | (órfão aqui) | `mismatch` L15648 em simd | nenhum | órfão |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| tipos `simd<T,N>`/`mask<N>` | verdadeira | L2396-2442 |
| "lane-wise `+ - * /`" | verdadeira | P31.2.5 |
| "comparisons producing `mask<N>`" | verdadeira em tipo; `!=` float diverge | P31.2.9 |
| "`select`/`any`/`all`/`none`" | verdadeira p/ uso correto; sem validação de tipos | P31.2.10/11 |
| "lane indexing" | verdadeira; **sem bounds check** | P31.2.14 |
| "reductions (add/min/max)" | verdadeira | P31.2.21 |
| "compile-time `shuffle`" | verdadeira | P31.2.19 |
| "bounds-checked `simd_load`/`simd_store`" | verdadeira em C; LLVM tipo do índice suspeito | P31.2.15 |
| "implemented on both backends" | parcial (ver divergências) | §1 |
| "unary -" (spec §2) | não afirmado no banner, mas spec afirma | P31.2.6 |
| "Surface deviations ..." | verdadeira | P31.2.4/17 |

## 4. Design ↔ spec
- Design §30 (select por lane), §31/§59 (load/store seguros por padrão): código obedece em C, não valida tipos de `select`.
- Spec §5.5 "any/all/none → reduce `<N x i1>`" vs código (cadeia): equivalente.
- Open decisions §12: lane count arbitrário (código aceita qualquer `i64>0`, sem teto), `reduce_and/or` incluídos (sim), conjunto de elementos (qualquer tipo, não restrito), API de masked load/store (ausente) — todas efetivamente decididas "aceitar tudo" sem registro.
- Interação com Fase 34: `native` lanes (`check.rs:2339`), `widen/narrow`, `gather/scatter` aparecem no mesmo `check_simd_builtin`; fora do escopo desta fase.

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | nomes HIR/MIR fictícios (STALE) |
| algoritmo | 1 | nada sobre tipagem de `select/any/all` (§5.1 genérico) |
| exemplo trabalhado | 0 | inexistente |
| tabela de erros | 1 | E3001 inexistente na prática; falta código p/ argumento de `any/select` não-mask, elemento inválido |
| interfaces | 1 | índice de `simd_load` (i32 vs i64) não especificado |
| critérios | 1 | "identical output" sem política NaN/int overflow |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| Indexação de lane sem checagem (estática/dinâmica) em C e LLVM | impl-defect | P31.2.14 | **alta** | ty `check_index`, codegen index_any |
| `select`/`any`/`all`/`none` aceitam argumentos de qualquer tipo; C gera código inválido, LLVM `false` | impl-defect | P31.2.10/11 | **alta** | ty `check_simd_builtin` |
| `simd != simd` (float): LLVM `one` vs C `une` — resultado difere com NaN | impl-defect | P31.2.9 | **alta** (miscompila) | codegen-llvm `types.rs:953` |
| Índice `i32` em `simd_load/store` sem `sext` para `i64` no LLVM (IR inválida p/ índice variável); testes só literais | impl-defect/test-missing | P31.2.15/16 | **alta** (UNVERIFIED exec.) | codegen-llvm |
| Unário `-`, `~`, `!mask`, `&`/`\|` em mask, bitops em float: aceitos sem diagnóstico | impl-defect | P31.2.6/8/12/22 | **alta** | ty `check_unary/check_binary` |
| Layout de `mask<N>`: C `uint8_t f[N]` (N bytes) vs LLVM `<N x i1>` (bit-packed em memória); `layout.rs:58` assume `N` bytes ⇒ campo `mask` em struct diverge entre backends | impl-defect | P31.2.12 | média | ty/codegen |
| Sem teto de lanes; `simd<T,1000000>` gera C/IR gigantes; `layout` trunca `lanes as u32` e `align_up` pode estourar (ver Fase 30 §6) | impl-defect | P31.2.2 | média | ty |
| Zero testes compile-fail/runtime-fail (E3001/E3003/E3004/bounds) | test-missing | P31.2.2/19/16 | média | 2026-11-01 |
| `reduce_*` sobre `Vector`; `shuffle(vec)` ⇒ `simd` (mistura os tipos distintos) | spec-defect | P31.2.13 | baixa | ty |
| `ReduceOp::Add` float em `SimdReduce` cairia na cadeia de máximo (latente; inalcançável pois HIR usa `VecReduceAdd`) | impl-defect (latente) | P31.2.21 | baixa | codegen-llvm `body.rs:2600-2620` |
| Spec §3 desatualizada; E3001 nunca emitido | spec-defect | P31.3.1 | baixa | docs |
| `mask<N>` em elemento de array fixo: passo de 9 bytes (N) no C e 16 no LLVM (`<9 x i8>` é preenchido a tamanho de vetor); a sonda por ponteiro é indeterminada (padding) | impl-defect | P31.2.12a | média | codegen-llvm (array de mask) |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-31.md`: banner L4-9 e "Surface deviations" L10-14.
- Mapa de código p/ regras não-OK: checker `check.rs::check_simd_builtin` (`select` L7714, `any/all/none` L7724 ⇒ exigir `Mask`), `check_unary`/`check_binary` (rejeitar por classe de elemento), `check_index` braço `Simd` (E0301 constante, `tn_bounds_check` dinâmico em `index_any` C/LLVM); LLVM `body.rs:882/2979` (`sext idx` ou usar `typed_operand`); `types.rs:953` (`Ne,true => "une"`).
- Tipos existentes: `TyKind::Simd/Mask`, `Rvalue::SimdCompare{op,lhs,rhs,ty}`, `MaskTest`, `hir::ReduceOp`, `hir::MaskTestOp`.
- Exemplo trabalhado sugerido: `let d = select(a > b, a, b); print(reduce_add(d));` (fonte → `SimdCompare` → `SimdSelect` → `VectorReduceAdd` → `fcmp ogt / select / extractelement+fadd`).
- Incógnitas: política de legalização de `N` grande (confiar em LLVM? C ignora); layout de `mask<N>` em memória; se `simd + escalar` deve existir.
