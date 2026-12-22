# Auditoria — Phase 50, área A: grafo de camadas, prelúdio, disponibilidade de alvo (§§1–2, §7 E5001–E5006)

Spec: `docs/plans/phase-50-core-standard-library.md` Revision 79 (arquivo real tem 1338 linhas, não 1031). Banner: "Done (with recorded deferrals ...)".
Código: `crates/resolve/src/layers.rs` (E5001), `crates/resolve/src/prelude.rs` + `modules.rs` + `table.rs` (E5004), `crates/resolve/src/stdlib.rs` (`source`, `check_capability_closure` E5002, `check_target_availability` E5005), `crates/driver/src/pipeline.rs:613-660` (call sites), `crates/ty/src/check.rs:1031 reject_raw_pointer_relation` (E5006).
Testes: `tests/layers/{core_only,core_alloc_freestanding,std_available_hosted,std_unavailable_freestanding,prelude_activation,prelude_import_required,nonnull_subtype,ptr_subtype,ptr_implements,ptr_interface_subtype,skeleton_compiles}.tn`, `tests/methods/result_map_error*.tn`; Rust: `layers.rs` (17 `#[test]`), `prelude.rs`, `modules.rs:533`, `stdlib.rs:6130-6240`, `driver/tests/packages.rs:358`, `pipeline.rs:1405`.
Sondas feitas nesta sessão (scratchpad, `tn check`): ver coluna Evidência ("sonda").

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P50.2.1.1 | Todo módulo de `core`/`alloc`/`std` tem camada normativa; pacote declara `layer` (E4401 se inválido) | §2.1 | OK | `layers.rs:module_layers`; `packages.rs:unknown_declared_layer_reports_e4401`, `declared_layer_assigns_the_package_and_reports_e5002` | |
| P50.2.1.2 | Inventário de módulos `core.*`/`alloc.*`/`std.*` existe | §2.1 | PARTIAL | `stdlib.rs:source` lista 15 core + 8 alloc + 9 std. `core.result`, `core.range`, `core.ptr`, `core.slice`, `core.metadata`, `std.net` são placeholders de 1 linha (`stdlib.rs:315,482,811,839,891,5216`) | tipos Result/Range/Ptr/NonNull/Slice são builtins do compilador, não declarações de biblioteca (P50-10) |
| P50.2.1.3 | `StringSlice` mora em `alloc.string` | §2.1 | OK | `stdlib.rs:ALLOC_STRING`; `tests/layers/alloc_string_slice.tn` | |
| P50.2.2.1 | `core→alloc`, `core→std`, `alloc→std` (direto/transitivo) rejeitados antes do codegen: E5001 | §2.2 | OK | `layers.rs:FORBIDDEN_LAYER_DEPENDENCY`; testes Rust `core_to_alloc_is_rejected`, `hidden_transitive_edge_is_not_legalized`, `qualified_reference_is_an_edge`; sondas pk1/pk2/pk3 (pacote `layer:"core"` importando `alloc.array`, `layer:"alloc"` importando `std.fs`, ref qualificada `std.time.now`) → E5001 | **sem teste `.tn`** (nenhum `//~ ERROR E5001` em `tests/`); `core_only.tn` cita E5001 só em comentário e é run-pass |
| P50.2.2.2 | Julgamento por grafo de módulos/pacotes, não por spelling | §2.2 | OK | `pipeline.rs:615 package_layer_table`; `layers.rs:package_layer_overrides_module_root` | |
| P50.2.3.1 | `core`/`alloc` sem libc/OS/threads/FS fora da camada: E5002 | §2.3, §7 | PARTIAL | `stdlib.rs:platform_requirements` só reconhece `extern(C)` fn, `extern(C)` global, `import c` | ver gap G-A1 |
| P50.2.3.2 | `core` não exige alocação de heap (E5002) | §7 E5002 | **MISSING** | sonda pk4: pacote `layer:"core"` com `extern(native) function tn_default_alloc(...)` → **aceito sem diagnóstico** (rc=0). `platform_requirements` ignora `extern(native)` por desenho (comentário `stdlib.rs:5856`) | aceita silenciosamente; ver G-A1 |
| P50.2.3.3 | `alloc` não inerentemente libc; allocators customizados de primeira classe | §2.3 | OK | `ALLOC_ALLOCATOR` (`Allocator` interface + `DefaultAllocator`); `tests/layers/alloc_allocator_surface.tn` | |
| P50.2.4.1 | Import de módulo std não executa init oculta; E5003 se exigisse | §2.4, §7 | **MISSING/DEFERRED(informal)** | `E5003` não aparece em nenhum `.rs` de `crates/`; só em `docs/plans/CHANGELOG.md:3378` ("no mechanical trigger") | §7 e §9.2 listam E5003 como condição rejeitável sem critério → ver G-A2 |
| P50.2.5.1 | Prelúdio fixo = `Result`, `Ordering`, `Iterator` (+ `Result.map_error`) | §2.5 | OK | `prelude.rs:PRELUDE_MEMBERS` (3); `tests/layers/prelude_activation.tn`; sonda a2 (nomes sem import: aceitos) | |
| P50.2.5.2 | `Equatable`/`Comparable`/`Hashable`/`Deref`/`UniquePtr`/`String`/`Array`/`Map` não são prelude-active (E0202 sem import) | §2.5, §9.2 | OK | `tests/layers/prelude_import_required.tn`, `hash_import_required.tn`; sondas b3 (`Deref`), b4 (`Hashable`), b5 (`UniquePtr`,`String`,`Array`,`Map`) → E0202 | só `Equatable` e `Hashable` têm teste `.tn`; Deref/alloc.* sem teste negativo |
| P50.2.5.3 | `Range*`, `Ptr<T>`, `NonNull<T>` (e `Slice`, `usize`) nomeáveis **apenas** após import de `core.range`/`core.ptr` | §2.5 lista, §9.2 linha 4 | DEVIATES | sonda b1/b2: `Range<i32>`, `Ptr<i32>`, `NonNull<i32>` aceitos sem import. Divergência registrada em `prelude.rs:35-52` (`CROSS_PHASE_COMPILER_TYPES`) | a spec §2.5/§9.2 não foi emendada para refletir; é DEVIATES conhecido, não STALE da spec |
| P50.2.5.4 | `Result.map_error<E2>` única extensão ativa globalmente | §2.5 | OK | `prelude.rs:check_prelude_extensions`; `tests/methods/result_map_error.tn` | |
| P50.2.5.5 | Importar módulo não ativa extensões; ativação só local/importada por nome | §2.5, §9.2 | PARTIAL | `modules.rs:380` E5004 em `check_extension_visibility`; `ty/check.rs:14620`. Mas **uma `extend` de stdlib não é ativável entre módulos** (`stdlib.rs:1930,1972,2138,3052`: contornado com interfaces nominais `ArrayAccess`/`StringSliceAccess`/`IoBuffer`) | o spec trata "named-extension import" como mecanismo geral; na prática só `core.iter.IteratorMethods` (ver área B) |
| P50.2.5.6 | Membro de prelúdio além do conjunto fixo / ativação implícita = E5004 | §2.5, §9.5#6 | UNTESTED | emitido: `prelude.rs:check_seeded_prelude/check_library_prelude`, `modules.rs:384`; testes só unitários Rust (`an_unregistered_seeded_member_is_e5004`, `library_extension_inactive_is_e5004`) | nenhum `.tn` negativo |
| P50.2.6.1 | Alvo sem facility `std`: E5005, nunca fallback | §2.6 | OK | `stdlib.rs:check_target_availability`; `tests/layers/std_unavailable_freestanding.tn` (`//~ ERROR E5005`), `core_alloc_freestanding.tn`, `std_available_hosted.tn` | |
| P50.2.6.2 | Alvo sem largura/op atômica: E4714 (reuso Phase 47) | §2.6 | OK | `ty/check.rs:7352,7393`; `tests/parallel/atomic_unsupported.tn` | |
| P50.2.6.3 | `core` usável freestanding | §2.6 | PARTIAL | `core_alloc_freestanding.tn` é `check-only` (`thumbv7em`), sem execução; módulos `extern(native)` (atomic, allocator…) em alvo fora dos 2 perfis v1 → E4909 (`runtime_binding_unsupported_target.tn`) | `core.atomic` fica indisponível em freestanding por E4909, apesar de §2.1 pô-lo em `core`; boundary decision anotada no teste |
| P50.7.E5006.1 | Smart pointer não subtipa/implementa `Ptr`/`NonNull`: E5006 | §4.5, §7 | OK | `ty/check.rs:1031`; `ptr_subtype.tn`, `nonnull_subtype.tn`, `ptr_implements.tn`, `ptr_interface_subtype.tn` | |
| P50.7.E5006.2 | E5006 também para "inherited raw-address/pointer-arithmetic/unchecked operations" | §7 E5006 | PARTIAL | só a relação de subtipo/implements é checada (`reject_raw_pointer_relation`) | a 2ª metade da condição não tem verificação; impossível herdar por composição, mas a spec promete |

## 2. Diagnósticos

| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E5001 | §2.2/§7 | `layers.rs:221 check_layer_graph` via `pipeline.rs:624` | Rust: `layers.rs` (17), `pipeline.rs:1405`; **sem .tn** | OK |
| E5002 | §2.3/§7 | `stdlib.rs:check_capability_closure` (só C ABI/`import c`) | Rust `stdlib.rs:6130-6240`, `packages.rs:358` | PARTIAL |
| E5003 | §2.4/§7/§9.2 | **nunca** | nenhum | MISSING (órfão: declarado, nunca emitido) |
| E5004 | §2.5/§7 | `modules.rs:384`, `prelude.rs`, `ty/check.rs:14624` | Rust apenas | UNTESTED em `.tn` |
| E5005 | §2.6/§7 | `stdlib.rs:5744` | `std_unavailable_freestanding.tn` | OK |
| E5006 | §4.5/§7 | `ty/check.rs:1035` | 4 `.tn` | OK (metade) |
| E4714 (reuso) | §2.6 | `ty/check.rs:7352` | `tests/parallel/atomic_unsupported.tn` | OK |
| E4702/E4703 (reuso) | §7, §9.2, §5.4 | **nunca emitidos** (`rg 'E470[23]' crates` vazio; Phase 47 emite 4701/4704–4709/4713–4715/4718) | nenhum | MISSING — ver área D |

## 3. Banner (afirmações da fase relativas a I1)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "Done (with recorded deferrals)" | **Inconsistente** com §10.2 | a coluna "Prerequisite/status" de I1, I2, I4, I5 em §10.2 ainda diz **Partial**; o banner/README dizem Done. Só I3 diz Done |
| "E5001 enforcement (direct/transitive ... package-level layer assignment)" | verdadeira | probes pk1–pk3 |
| "E5005 ... E5002 capability closure for extern(C) functions and globals and import c (rev 61)" | verdadeira | `platform_requirements` |
| "E5003 still has no import-time-work trigger" | verdadeira, mas esconde que §7/§9.2/§11.6 prometem "E50xx allocated/registered" | E5003 nunca emitido |
| "§10.2 I1-skeleton reconciliation" (parágrafo final de §10.2 afirma que o skeleton **não** tem `core.hash`, que `AllocError` é struct com `u64`, `alloc.collections` declara `Deque`) | **STALE/falsa** | `stdlib.rs:CORE_HASH`, `ALLOC_ALLOCATOR` (enum `AllocError`), `alloc_v1_collection_names.tn`; o parágrafo contradiz o banner e o resto da §5 |
| "Revision 79" no cabeçalho mas §0 diz "no frozen phase is superseded at Revision 8", "P50-09 resolved at Revision 8" | STALE de baixa gravidade | texto histórico de revisão misturado com normativo |

## 4. Design ↔ spec
Ver `docs/audit/design-typednative-phase-50-core-standard-library.md`. Nesta área: a camada `core` do design inclui `core.io`/`core.encoding`; a spec adota (P50-09). OK.

## 5. Qualidade da spec (0/1/2)

| Item | Nota | Falta |
|---|---|---|
| Modelo de dados | 1 | camada = rótulo; sem definição de "capability closure" (lista de fachadas proibidas) |
| Algoritmo por pass | 1 | E5002 não define critério: qual `extern`/runtime binding conta como "libc/OS/heap" |
| Exemplo trabalhado | 0 | nenhum exemplo fonte → diagnóstico |
| Tabela de erros | 1 | E5003 sem critério; E5006 2ª metade sem critério |
| Interfaces entre estágios | 1 | onde E5001 roda (antes de resolução) só no código |
| Critérios de aceite | 1 | §11 DoD é de redação ("specifies"), não verificável |

## 6. Gaps candidatos

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| G-A1 `core` pode ligar o alocador de runtime por `extern(native)` sem E5002 (sonda pk4) | impl-defect + spec-defect (critério ausente) | P50.2.3.2 | média (aceita silenciosamente; núcleo da promessa 50-R1) | resolve/stdlib.rs |
| G-A2 E5003 declarado/prometido (§7, §9.2) mas sem critério nem emissão | spec-defect | P50.2.4.1 | baixa | spec |
| G-A3 Banner "Done" contradiz §10.2 "Partial" em I1/I2/I4/I5; parágrafo "I1-skeleton reconciliation" obsoleto | spec-defect | — | média (rastreio de status) | docs |
| G-A4 `Range*`/`Ptr`/`NonNull` nomeáveis sem import; spec §2.5/§9.2 não reflete | spec-defect (DEVIATES registrado só no código) | P50.2.5.3 | baixa | spec/Phase 40 |
| G-A5 Sem teste `.tn` para E5001/E5004 | test-missing | P50.2.2.1, P50.2.5.6 | baixa | 2026-11-01 |
| G-A6 `a == b`/`a < b` sobre struct é aceito e quebra no LLVM (ver área B) | impl-defect | §3.2/§9.5#9 | alta | ty |

## 7. Dados para v2
- Mover para `docs/status/phase-50.md`: todo o banner (linhas 3–6 do arquivo), a coluna "status" de §10.2 (I1–I5), o parágrafo "I1-skeleton reconciliation", e as notas "**Implementation (rev N)**" intercaladas em §3–§6.
- Mapa: E5001 `resolve::layers::check_layer_graph`; E5002 `resolve::stdlib::check_capability_closure` (+ `platform_requirements`); E5004 `resolve::prelude::{check_seeded_prelude,check_prelude_extensions,check_library_prelude}` + `resolve::modules::check_extension_visibility`; E5005 `resolve::stdlib::check_target_availability`; E5006 `ty::check::reject_raw_pointer_relation`.
- Incógnitas: critério de E5002 para bindings `extern(native)` (lista permitida por módulo?); critério de E5003.
- Sem auditar: `TargetEnv::of_triple` cobertura de alvos; `package_layer_table` para dependências transitivas entre pacotes.
