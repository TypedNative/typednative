# Auditoria — Phase 18 GC (Non-moving)

## 0. Cabeçalho
- spec: `docs/plans/phase-18-gc-non-moving.md`, Revision 5 (frozen). Banner: "Implementation status: Done — with recorded deferrals (§12): precise descriptors cover every codegen heap allocation site ..., on top of the conservative non-moving mark-and-sweep. Rev 5 adds the thread-safe runtime foundations ..."
- designs: `docs/DESIGN.md` (GC/regiões; "design §18, §27–§28" citados), `docs/design/design-adjust.md` → ver `design-design-adjust-g4.md`.
- código verificado: `crates/runtime-c/src/lib.rs` (`GC_RUNTIME`: `tn_gc_alloc_desc`, `tn_gc_collect`, `tn_gc_mark`, `tn_gc_scan`, `tn_gc_safepoint`, `tn_gc_thread_enter/exit`, `tn_alloc_checked_desc`), `crates/codegen-c/src/types.rs:emit_trace_value` (l.463), `crates/codegen-llvm/src/types.rs:emit_trace_value` (l.488), `crates/codegen-c/src/globals.rs` (`tn_trace_slice`), `crates/codegen-c/src/runtime.rs` (main + `tn_gc_init`), `crates/link/src/lib.rs:build_c`.
- testes: Rust `crates/driver/tests/codegen.rs` (`gc_allocates_and_collects`, `*_gc_survival`, `per_instance_gc_metadata_*`, `enum_*_gc*`, `fixed_array_gc_differential`, ~15 com `TN_GC_THRESHOLD=1`), `crates/runtime-c/tests/threadsafe_gc.rs` (2), `tests/arrays/fixed_array_gc.tn` (único `.tn` com `run-env: TN_GC_THRESHOLD`).

## 1. Inventário de regras
| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P18.3.u1 | `ObjectHeader={mark,desc,size}` antes do payload | §3,§11.3 | DEVIATES | `tn_gcobj{mark,size,desc,next,payload}` (lib.rs:42) — header com `next` (lista intrusiva) e `payload` ponteiro; payload alinhado dentro do bloco `malloc` | equivalente funcional |
| P18.3.u2 | `TypeDesc{size,align,trace(payload,marker)}` | §3 | DEVIATES | `tn_typedesc{size,align,trace(payload,size,marker)}` | assinatura ganhou `size` (rev 4, registrado) |
| P18.3.u3 | `FieldKind`, `fields` | §3 | MISSING | não existe; trace é gerado direto | spec stale (campo "optional") |
| P18.3.u4 | `Heap.free_lists` por size class | §3,§2 | DEFERRED | `malloc` por objeto + `free` no sweep (lib.rs:313,235); banner §12 | ok (declarado) |
| P18.3.u5 | `Roots{global_roots, stack_bottom}` | §3,§4 | PARTIAL | só `stack_bottom`; `tn_gc_add_root`/`tn_gc_remove_root` **não existem** (`rg` sem resultado) | ver §6 (globals não são raízes) |
| P18.4.1 | `tn_gc_init(stack_bottom)` | §4,§5.1 | OK | lib.rs:272; `main` gerado `codegen-c/runtime.rs:136`, LLVM `runtime.rs:308` | |
| P18.4.2 | `tn_gc_alloc(size,align,desc)` | §4 | OK | `tn_gc_alloc_desc` lib.rs:307; `tn_gc_alloc(size,align)` = desc 0 | |
| P18.4.3 | `gc_mark`/`gc_sweep` | §4 | DEVIATES | `tn_gc_mark`/`tn_gc_mark_and_sweep` (único) | nomes |
| P18.4.p1 | alloc devolve memória zerada | §4 pós | OK | `memset(payload,0,size)` l.327 | |
| P18.4.p2 | Nenhum objeto vivo coletado | §4 pós, §6.1 | PARTIAL | conservador; ver P18.5.4 (registradores) e globals | testes só em `-O0` |
| P18.4.p3 | Coleta disparada acima do threshold | §4 pos | OK | `tn_gc_mark_and_sweep` faz pacing: `max(min, 2*live)` apos o sweep, salvo `TN_GC_THRESHOLD` (pinado); o `tn_gc_header` da coleta usa o indice ordenado (O(log n)) - A18-05; `gc_pacing` verifica 1 MiB -> 2 MiB e 4096 pinado (A18-04) | `gc_pacing` |
| P18.5.2 | Alloc: pop free block, header, collect se > threshold | §5.2 | DEVIATES | malloc direto | free list deferida |
| P18.5.3 | Mark precisa, worklist | §5.3 | DEVIATES | `tn_gc_mark` **recursivo** (lib.rs:121-133), sem worklist | pilha C pode estourar em listas longas (ex.: lista encadeada de 1e6 nós) — UNVERIFIED |
| P18.5.3b | Validação de ponteiro: "valid object ptr" | §5.3 | OK | `tn_gc_header` varre `tn_gc_objects` (interior ptr aceito) | O(N) por palavra |
| P18.5.4a | Scan conservador de stack | §5.4 | OK | `tn_gc_scan` (alinhamento corrigido) lib.rs:142; `class_handle_stack_root_gc_survival` | |
| P18.5.4b | Spill de registradores callee-saved / setjmp | §5.4 | MISSING | `rg setjmp|__builtin_unwind_init|getcontext` sem resultado | banner admite só "very low thresholds"; na verdade vale para qualquer coleta em `-O>0` |
| P18.5.5a | Trace por tipo: struct/tuple/array | §5.5 | OK | `emit_trace_value` C types.rs:538-558 | |
| P18.5.5b | Enum: switch na tag | §5.5 | OK | types.rs:517-537; `enum_heap_payload_gc_survival`, `enum_nested_heap_payload_gc_survival` | |
| P18.5.5c | Optional/Result payload ativo | §5.5 | OK | types.rs:502-513; `tn_result_map_error` (threshold 1) | |
| P18.5.5d | Strings/slices: marca campo `ptr` | §5.5 | OK | types.rs:477,494 | |
| P18.5.5e | Closure env: precisa | §5.5 (banner) | OK | `tn_trace_env{id}` types.rs:443-455; `closures_make_counter`/`closure_captures_string` (sem threshold=1) | |
| P18.5.5f | Raw `Ptr`/`NonNull`/`AlignedPtr` | §5.5 (implícito) | PARTIAL | `emit_trace_value` `_ => {}` ignora `Ptr`/`NonNull` | bloco só alcançável por ponteiro cru dentro de objeto com descritor preciso é coletado (ver §6) |
| P18.5.6 | Sweep: free não-marcado, limpa marcas | §5.6 | OK | lib.rs:226-237 | sem teste unitário direto |
| P18.5.7a | Safepoint STW cooperativo, par com `saved_sp` | §5.7 rev 5 | PARTIAL | `tn_gc_safepoint` lib.rs:163; `threadsafe_gc.rs::concurrent_gc_stress_preserves_live_roots` | thread parked não tem registradores salvos (só `&self`) |
| P18.5.7b | Registro/desregistro sincronizado com stop | §5.7 | OK | `tn_gc_register/unregister` | |
| P18.5.7c | "Locals memory-resident across alloc" (alloca model) | §5.7,§11.5 | DEVIATES | LLVM: `-O2` promove allocas (mem2reg); C: locals C normais; nenhum `volatile`/spill (`rg volatile` sem hit relevante) | o constraint "frozen" não é imposto em `-O1+`; sem teste com `-O2`+`TN_GC_THRESHOLD=1` |
| P18.6.2 | Todo campo gerenciado é traçado | §6.2 | PARTIAL | ver P18.5.5f | |
| P18.6.5 | Metadata == layout concreto | §6.5 | OK | descritores gerados da mesma fonte (`type_fields_of`); `per_instance_gc_metadata_distinct_descriptors` | |
| P18.6.6 | Coleta só em safepoints registrados | §6.6 | OK | só em `tn_gc_alloc_desc`/`tn_gc_collect` | |
| P18.6.8 | Regiões por thread | §6.8 | OK | `_Thread_local tn_current_region`; `threadsafe_gc.rs::region_stacks_are_thread_local` | |
| P18.7.u1 | Validador de heap em modo debug | §7 | MISSING | não existe | "may" — baixa |
| P18.8.1 | Teste: alocar muitos, coletar, afirmar coletado | §8 | OK | `crates/runtime-c/tests/gc_collection.rs`: 64 objetos inalcancaveis -> `tn_gc_object_count` volta ao baseline (0 -> 0); objeto enraizado sobrevive (0 -> 1) e o payload permanece - A18-06 | `unreachable_objects_and_cycles_are_collected` |
| P18.8.2 | Teste: ciclo coletado | §8,§9.2 | OK | dois objetos apontando um para o outro, sem raiz, sao coletados (0 -> 0) - A18-06 | `unreachable_objects_and_cycles_are_collected` |
| P18.8.3 | Teste: grafo via stack local sobrevive | §8 | OK | `class_handle_stack_root_gc_survival`, `interface_collection_gc_survival` | |
| P18.8.4 | Stress threshold baixo | §8 | OK | ~15 testes `TN_GC_THRESHOLD=1` em `codegen.rs` | só `-O0` |
| P18.8.5 | Unit: trace por tipo | §8 | PARTIAL | testes de sobrevivência por tipo (enum, slice, class, iface) em `codegen.rs`; nenhum de `Result<…>`+`Optional` aninhado direto no `.tn` | |
| P18.8.6 | Unit: reuso de free list / sem double free | §8 | DEFERRED | sem free list | |
| P18.8.7 | Retenção conservadora documentada | §8,§9.5 | PARTIAL | comentário em lib.rs:1-8; nenhum teste | |
| P18.12.u1 | Descritor preciso em **todo** site de alocação | banner | UNVERIFIED | `tn_alloc_checked_aligned` usa desc=0 (conservativo) para `tn_default_alloc` e buffers sem desc | "every codegen site" não conferido site a site |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E9xxx ICE (metadata/header inválido) | §7 | nenhum (runtime C sem asserts; `tn_gc_header` apenas devolve 0) | — | MISSING (fraco) |
| runtime: `tn_default_abort` "aborted (allocation failure)" | ausente da spec 18 (Phase 50 §6.1) | lib.rs:~788 | — | órfão |
| `tn_gc_alloc_desc` devolve 0 em OOM | não especificado | lib.rs:314 | — | spec-gap |

## 3. Banner
| Afirmação | Veredicto | Evidência |
|---|---|---|
| descritores precisos em closure env / string / class / slice-column | VERDADEIRA | `tn_trace_env`, `tn_desc_bytes`, `tn_trace_slice` |
| "every codegen heap allocation site" | NÃO VERIFICÁVEL | P18.12.u1 |
| rev 5 thread-safe (lock, atomics, TLS regions, register, STW) | VERDADEIRA | lib.rs:60-267, 342 |
| "may miss register-resident roots at very low thresholds" | FALSA/enganosa | não depende do threshold: qualquer coleta a `-O1+` pode perder raiz só em registrador callee-saved |
| allocator `malloc`/`free` sem size classes | VERDADEIRA | lib.rs:313 |
| "no async/parallel language surface is exposed" | STALE | `tn_parallel_for`, `tn_mutex_*`, `tn_channel_*` existem no runtime e há `ParallelFor` em MIR |

## 4. Design ↔ spec
- Spec §3 `Roots.global_roots` e `tn_gc_add_root` ausentes: nenhuma raiz global (variáveis `static`/globais do C/LLVM não são varridas). Phase 45 só aceita inicializadores de globais constantes (E4502), mas um `let` global mutável de tipo string/classe reatribuído em runtime não foi verificado (UNVERIFIED).
- §5.2 "free list" vs. implementação (declarado).
- Regiões: objetos de região são `malloc` fora da lista GC (`tn_alloc_checked_desc`); seus payloads **não são varridos**, e o GC não os conhece — ponteiros de objeto-de-região para objetos GC dependem de a pilha ainda os segurar. A spec 18 §6.8 só trata thread-safety; semântica GC×região é Phase 21.
- §10 "Interior pointers": implementado (aceita), mas não documentado/testado.

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | campos reais divergem (`next`, `payload`, assinatura de trace) |
| algoritmo | 1 | worklist vs recursão; threshold adaptativo não definido |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | só "E9xxx" genérico |
| interfaces | 1 | roots API inexistente; rev 5 não lista `tn_gc_thread_enter/exit/safepoint` em §4 |
| critérios de aceite | 1 | "freed/never freed" sem teste afirmando coleta |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Sem spill de registradores callee-saved no coletor nem no thread parked; alloca-model não vale em `-O1+` (mem2reg / C) → raiz só em registrador pode ser liberada (use-after-free silencioso) | impl-defect | P18.5.4b, P18.5.7c | alta | runtime-c / link |
| Campos `Ptr<T>`/`NonNull<T>` não são traçados por descritores precisos; bloco GC (`tn_default_alloc`) alcançável só por ponteiro cru dentro de objeto com descritor (ex.: campo `Rc`/`Array` em `class`) pode ser coletado | UNVERIFIED impl-defect | P18.5.5f, P18.6.2 | alta | codegen-c/llvm types.rs + Phase 50 |
| Sem raízes globais (`tn_gc_add_root` inexistente); global mutável com valor heap (confirmado por leitura no crate-review: raiz = só pilha; severidade elevada de média para alta em 2026-10-12) | impl-defect | P18.3.u5 | alta | runtime-c / Phase 45 |
| (**fechado**, A18-04) Threshold fixo e `tn_gc_header` linear: o pacing adaptativo (`max(min, 2*live)`, A18-05) e o indice por coleta ja resolvem o custo; `gc_pacing` fixa o comportamento (1 MiB -> 2 MiB; `TN_GC_THRESHOLD` pinado) | perf | P18.4.p3 | media | runtime-c |
| Mark recursivo (sem worklist): cadeia profunda estoura a pilha C | UNVERIFIED impl-defect | P18.5.3 | média | runtime-c |
| (**fechado**, A18-06) Nenhum teste afirmava que objetos inalcancaveis/ciclos sao coletados; `gc_collection.rs` prova 64 objetos inalcancaveis e um ciclo de dois no heap gerenciado, com objeto enraizado como controle | test-missing | P18.8.1,2 | media | tests/runtime-c |
| (**fechado**, A18-07) Banner stale (register roots, 'no parallel surface'): o §12 do plano agora declara o spill de callee-saved (P18.5.4b/A18-01) e a superficie paralela existente (`ParallelFor` em MIR; runtime), com execucao em fallback de um slot | spec-defect | - | baixa | docs |
| (**fechado**, A18-08) Regiao: o payload nao era varrido nem estava na lista do GC; A21-03 poe todo bloco de regiao vivo em `tn_region_blocks` e `tn_gc_mark_and_sweep` varre o payload conservadoramente (teste `gc_region`: `0 1 0`) | design-open | - | media | phase 21 |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-18.md`: banner inteiro (l.3-28), §12 integralmente (tudo é estado).
- Mapa de código: coletor `runtime-c::GC_RUNTIME`; descritores `codegen-{c,llvm}::types::emit_trace_value` + `globals.rs` (slice); root init `codegen-*/runtime.rs` (main).
- Falta criar: `tn_gc_add_root/remove_root` ou varredura de seções de dados; spill (`__builtin_unwind_init`/`setjmp`) em `tn_gc_mark_and_sweep` e em `tn_gc_safepoint`; worklist explícita; índice de endereços para `tn_gc_header` (landou em A18-05); limiar adaptativo (landou em A18-05).
- Exemplo sugerido: `tests/arrays/fixed_array_gc.tn` com `run-env: TN_GC_THRESHOLD=1` (fonte → desc C → `marker`).
- Incógnitas: política de globais gerenciados; interação região×GC (precisa spike com Phase 21).
