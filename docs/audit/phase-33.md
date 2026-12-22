# Auditoria — Phase 33 Target Features & Floating-Point Modes

## 0. Cabeçalho
- spec: `docs/plans/phase-33-target-features-fp.md`, Revision 1 (frozen). Banner: "Done — `--target-cpu` and `--target-feature` (repeatable `+f`/`-f`) are parsed and forwarded to clang as `-march=` / `-m<feat>`/`-mno-<feat>`; `-O{0,1,2}` is forwarded to clang on both ...; `--target-triple` sets the emitted LLVM module triple (default `x86_64-pc-windows-msvc`). Strict floating-point is the default; `@fast_math` on a function makes the LLVM backend emit `fast` flags ... **Caveat:** the C backend remains strict under `@fast_math` ... E3301/E3302 ... E3303 ..."
- designs: `docs/design/native-vector-matrix-simd.md` §§44, 51-52, 61.17-18.
- código verificado:
  - `crates/link/src/lib.rs:79-130 target_args`, `:137-190 validate_target_options / is_valid_target_name`, `:205-260 native_simd_lanes`, `:273-300 build_c`, `:325-360 build_llvm`, testes unitários L440-495.
  - `crates/driver/src/cli.rs:56-62, 187-190, 353-400` (flags), `pipeline.rs:273-290` (validação), `:1265, 1315, 1368` (opt/target ao backend).
  - `crates/codegen-llvm/src/runtime.rs:78-100` (atributos `target-cpu`/`target-features`), `:166-200` (triple/datalayout), `body.rs:10` (`current_fast`), `:2261, 2293, 4185-4205` (flags `fast`).
  - `crates/ty/src/check.rs:3873-3883` (`tables.fast_math`), `:4084-4112` (E3303), `:777-790` (variante).
  - `crates/codegen-c/src` — **nenhum** emissor de `#pragma clang fp`/atributo (`rg fp_contract|fast_math` vazio).
- testes: `tests/target/{cpu_bad,feature_bad,feature_conflict,fast_math_args,fast_math_let,fast_math_struct,fast_math_variant}.tn` (7, todos compile-fail); Rust: `link/src/lib.rs` (≈6 unitários), `cli.rs:440-460`, `codegen.rs`: `llvm_ir_preserves_target_cpu_and_feature_overrides` L7144, `target_cpu_validation_*` L7868-7903, `target_validation_accepts_well_formed_options` L7903, `fast_math_misplaced_reports_e3303` L7923, `fast_math` L7823, `llvm_target_cpu_native_remains_driver_resolved` L8759, `llvm_fast_math_flags_float_reduce_chain` L8816, `native_simd_width` L7106.

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P33.2.1 | `--target-cpu=<name>` (incl. `native`) | §2 | OK | `cli.rs:367-376`; `link/lib.rs:84-90`; `link` unit `target_args_roundtrips_options_fields` | |
| P33.2.2 | `--target-feature=+f/-f` repetível | §2 | OK | `cli.rs:377-401`; `link/lib.rs:90-104` | forma sem sinal (`avx2`) aceita como `+` (não na spec) |
| P33.2.3 | `-O{n}` chega ao clang em C e LLVM | §2/§4/§9.1 | OK | `link/lib.rs:284 build_c`, `:337 build_llvm`; `pipeline.rs:1315,1368` | UNTESTED: nenhum teste afirma `-O2` no comando; `-O3/-Os` rejeitados (`cli.rs:353-356`, §12 aberta) |
| P33.2.4 | Default `-O0` quando não especificado | §4 | OK | `cli.rs:123 opt_level: 0` | |
| P33.2.5 | `-march=<cpu>` (C: `-march/-mcpu/-target`) | §4/§5.2 | OK | `link/lib.rs::target_args`: `-mcpu=` para aarch64/arm, `-march=` para x86; unit `target_args_uses_mcpu_and_target_features_on_aarch64` (A33-03) | clang 22 aceita `-mcpu=apple-m1` e rejeita `-march=apple-m1` |
| P33.2.6 | `-m<feat>` / `-mno-<feat>` | §5.2 | OK | x86 mantem `-m<feat>`/`-mno-`; nao-x86 usa cc1 `-Xclang -target-feature -Xclang ±feat` (`target_args`, A33-03) | clang 22 aceita `+neon`/`-neon` via cc1 |
| P33.2.7 | Triple configurado substitui o hardcoded | §2/§4.4 | OK | `codegen-llvm/runtime.rs::module_target`: o triple configurado carrega o **datalayout real** da arquitetura (x86_64/aarch64 × windows/elf/darwin, strings do clang 22) e o default (sem flag) e o triple do host, nao Windows; arquitetura desconhecida e **E9003** | `target_tests` (unit), `llvm_module_carries_the_configured_target_layout` |
| P33.2.8 | `--target=<triple>` repassado ao clang | (banner) | OK | `link/lib.rs:73-77` | |
| P33.2.9 | Strict FP default: sem reassociação/FMA/recíproco | §2/§6.1/§11.1 | UNTESTED | `link/lib.rs:284,337`: **nenhum** `-ffp-contract=off`/`-fno-fast-math` (spec §4 lista `-ffp-contract=...`); C gera uma operação por temporário (`body.rs:1039 Rvalue::Binary`), então o default `-ffp-contract=on` do clang só fundiria dentro de uma expressão (`VectorReduceAdd`: só somas) | Estrito **por construção acidental**; sem teste "FMA-sensitive"; com `-march=haswell/+fma` nenhum teste afirma saída idêntica (§8 run-pass ausente). **Média** |
| P33.2.10 | `@fast_math` em função ⇒ flag `fast` LLVM | §2/§5.3 | OK | `check.rs:3873-3883`; `body.rs:10, 4185-4190, 4205, 2261, 2295`; `llvm_fast_math_flags_float_reduce_chain` | `fast` só em `fadd/fsub/fmul/fdiv/frem/fneg` e cadeia de reduce; não em `fcmp`, `llvm.sqrt/minnum` |
| P33.2.11 | `@fast_math` também em **blocos** | §2/§12 | MISSING | `check.rs:4090-4107`: só em declaração de função; em `let`/struct/variante ⇒ E3303 | sintaxe de bloco não existe; spec §12 aberta, código assume "só função" |
| P33.2.12 | `@fast_math` em método de classe/`extend`/interface | §2 | UNVERIFIED | `MethodDecl` sem `attributes` (`ast/node.rs:611-634`); `collect_alignments` só `Item::Fn` (L3873) | Provável erro de sintaxe, não E3303; sem teste |
| P33.2.13 | `@fast_math` aplica a closures/aninhadas | §2 | UNVERIFIED | `body.rs:10 tables.fast_math.contains(&body.owner)`; owner de lambda não verificado | |
| P33.2.14 | C backend honra `@fast_math` | §2/§5.3/§6 | DEVIATES (documentado) | nenhum `#pragma clang fp reassociate(on)`/`__attribute__` em `codegen-c` | banner/caveat declara; spec §2 "Vector/matrix arithmetic respects the selected FP mode" não ajustada. **Diferencial por design** |
| P33.2.15 | `--target-*` nunca altera a saída | §6.3 | PARTIAL | idem P33.2.9; `native_simd_lanes` (`link/lib.rs:205-250`): `simd<T, native>` depende de CPU/triple ⇒ **tipo** muda, logo `size_of`/lanes observáveis | por Fase 34 isso é intencional; spec 33 §6.3 não o ressalva |
| P33.2.16 | `native_simd_lanes("native")` = 8 | (Fase 34) | DEVIATES | `link/lib.rs:243-246`: "assumed AVX2" sem sondar o host | host AVX-512/SSE-only reportam 8 |
| P33.4.1 | `clang_args(target, fp)` único e testado | §4/§10 | PARTIAL | `target_args(&Target)` sem `FpMode`; sem argumento de FP | spec §4 assinatura inexistente (STALE); mapeamento de flags FP ausente |
| P33.4.2 | `apply_fp_mode(mode, module)` | §4 | STALE | inexistente; `fast` aplicado inline por instrução (`body.rs:4185`) | |
| P33.4.3 | Threading de `FpMode` de `@fast_math` em HIR/MIR | §5.3 | DEVIATES | `tables.fast_math: HashSet<DefId>` consultado no codegen LLVM; HIR/MIR não carregam `FpMode` | |
| P33.7.1 | E3301 CPU desconhecida | §7 | DEVIATES (documentado) | `link/lib.rs:137-165`: validação **sintática** (`is_valid_target_name`); `haswe11` passa | banner declara; CPU realmente desconhecida ⇒ falha tardia de clang (E0702/E0803) |
| P33.7.2 | E3302 feature desconhecida/contraditória | §7 | PARTIAL | `link/lib.rs:166-190`: sintática + conflito `+f`/`-f`; `tests/target/{feature_bad,feature_conflict}.tn` | idem |
| P33.7.3 | E3303 `@fast_math` em posição inválida | §7 | OK | `check.rs:4086-4107, 777-790`; `tests/target/fast_math_{args,let,struct,variant}.tn`; `codegen.rs:7923` | `@fast_math(strict)` ⇒ E3303 (args) |
| P33.7.4 | W3301 otimização não aplicada | §7 | MISSING | `rg W3301` só na spec | nunca emitido; spec não define quando aplica |
| P33.8.1 | run-pass: default vs `--target-cpu=native` saída idêntica | §8 | MISSING | nenhum teste executa com `--target-cpu` | |
| P33.8.2 | unit `clang_args` p/ `-O0/-O2`, `+avx2`, `+fma`, `native` | §8 | PARTIAL | `link/lib.rs` unit cobre `native/avx2/fma`; `-O` não faz parte de `target_args` | |
| P33.8.3 | codegen-check strict vs fast em expressão sensível a FMA | §8 | MISSING | `codegen.rs:7823 fast_math` usa `x*x+x` em `3.0` (insensível) e só afirma `12` | não afirma presença de `fast` nem diferença |
| P33.9.4 | Suíte diferencial verde em strict **e** fast | §9.4 | UNVERIFIED | só um caso `fast` | |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E3301 | §7 CPU desconhecida | `link/lib.rs:151` via `pipeline.rs:273` | `tests/target/cpu_bad.tn`; `codegen.rs:7868`; link unit L450-462 | OK (sintático) |
| E3302 | §7 feature | `link/lib.rs:166,177` | `feature_bad.tn`, `feature_conflict.tn`; unit L471-489 | OK (sintático) |
| E3303 | §7 posição | `check.rs:784-790, 4086-4107` | `tests/target/fast_math_*.tn`, `codegen.rs:7923` | OK |
| W3301 | §7 | — | — | declarado e nunca emitido |
| E0702/E0803 (clang tardio) | (banner) | link failure | — | órfão (caminho de CPU/feature semanticamente desconhecidos) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "--target-cpu / --target-feature ... forwarded as `-march=`/`-m`/`-mno-`" | verdadeira | `link/lib.rs:79-104` |
| "`-O{0,1,2}` forwarded on both C and LLVM paths" | verdadeira | `link/lib.rs:284, 337` |
| "`--target-triple` sets the emitted LLVM module triple (default x86_64-pc-windows-msvc)" | verdadeira | `runtime.rs:166-180` (datalayout é x86 para qualquer triple) |
| "Strict FP is the default" | verdadeira (acidentalmente; ver P33.2.9) | |
| "`@fast_math` ... LLVM backend emit `fast` flags (`fadd fast`, `fmul fast`, `fneg fast`, vector ops)" | verdadeira | `body.rs:2261-2270, 4185-4205` |
| "C backend remains strict under `@fast_math`" | verdadeira | nenhuma saída de pragma em `codegen-c` |
| "E3301/E3302 reject malformed values early (syntactic shape)" | verdadeira | `link/lib.rs:137` |
| "E3303 rejects `@fast_math` outside function declarations" | verdadeira p/ let/struct/campo/variante; método UNVERIFIED | `check.rs:4086` |
| "fixtures under `tests/target/`" | verdadeira (7) | |

## 4. Design ↔ spec
- Design §44 "SIMD não implica fast math": código OK (flag só por atributo).
- Design §51 (flags de target) vs spec §4: spec cita `-ffp-contract`/`-mcpu`, código não emite; spec §5.3 cita threading de `FpMode` por HIR/MIR (nunca ocorreu).
- Decisões abertas §12: sintaxe do `@fast_math` (código escolheu **função, sem argumentos**), `@target_feature` guard (não existe), `-O3/-Os` (rejeitados) — todas efetivamente decididas.
- Política de overflow/shift (tarefa do auditor): a Fase 33 não define política numérica inteira; `-O2` + `add` sem `nsw` (LLVM) vs C com `int` (UB de overflow) tornam o diferencial dependente de otimização. Fora do escopo da spec, mas relevante para "mesma saída sob `--target-cpu`". Ver §6.

## 5. Qualidade da spec (0/1/2)
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `TargetConfig`/`FpMode` não existem como tipos (`Target` string-based) |
| algoritmo | 1 | mapeamento FP por flag do clang não definido; semântica de `fast` por operação |
| exemplo trabalhado | 0 | |
| tabela de erros | 1 | W3301 sem gatilho; E3301/E3302 semânticos × sintáticos |
| interfaces | 1 | `clang_args(target, fp)` inexistente |
| critérios | 1 | "differential green under fast" sem caso sensível; sem teste de equivalência por CPU |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| Nenhum `-ffp-contract=off` no C path; "strict" depende de a geração C emitir uma operação por statement e do default do clang; sem teste com FMA habilitado | impl-defect/test-missing | P33.2.9, P33.2.15, P33.8.1/3 | **média-alta** (silencioso: saída muda com `-march=haswell` se a geração mudar) | link, codegen-c |
| `@fast_math` ignorado no C backend (divergência diferencial por design) e sem diagnóstico/aviso ao usuário | spec-defect/impl | P33.2.14 | média | codegen-c |
| (**fechado**, A33-03) `-march=` era usado para CPUs AArch64 e features nao-x86 viravam `-m` invalido; agora `-mcpu=` em aarch64/arm e `-Xclang -target-feature` para features fora de x86 | impl-defect | P33.2.5/6 | media | link |
| (**fechado**, A33-04) O datalayout era x86 para qualquer triple e o default era Windows em qualquer host; agora o layout segue arquitetura/formato e o default e o host, com E9003 para arquitetura sem layout conhecido | impl-defect | P33.2.7 | media | codegen-llvm/runtime.rs |
| E3301/E3302 só sintáticos; CPU inexistente chega ao clang como erro tardio | design-open (documentado) | P33.7.1/2 | baixa | link |
| `@fast_math` em método/closure sem caminho verificado nem teste | test-missing | P33.2.12/13 | média | 2026-11-01 |
| W3301 declarado e nunca emitido | spec-defect | P33.7.4 | baixa | docs |
| `native` ⇒ 8 lanes presumido | impl-defect | P33.2.16 | baixa | link |
| `tables.fast_math` por `DefId`: instâncias genéricas e closures herdam por owner; não confirmado | impl/UNVERIFIED | P33.2.13 | baixa | codegen-llvm |

## 7. Dados de conversão para v2
- Mover para `docs/status/phase-33.md`: banner inteiro (L4-18) incl. caveat do C backend.
- Mapa de código: CLI `driver/src/cli.rs`, validação `link::validate_target_options`, flags `link::target_args`, comandos `link::build_c/build_llvm`, FP `ty/check.rs::validate_attrs_for` (E3303) + `tables.fast_math` + `codegen-llvm/body.rs:current_fast`. A criar (se desejado): `FpMode` por `DefId`, `-ffp-contract=off` no clang, pragma `clang fp reassociate` em C, teste FMA.
- Exemplo trabalhado sugerido: `@fast_math function f(a: f64, b: f64, c: f64): f64 { return a*b + c; }` ⇒ IR `fmul fast`/`fadd fast` (verificável) e C sem pragma.
- Incógnitas: semântica de `fast` em chamadas a `llvm.sqrt/minnum`; nome do atributo para blocos; mapeamento `--target-cpu` por família de arquitetura.
