# Auditoria — Phase 47 Async, concorrência e paralelismo de CPU

## 0. Cabeçalho

- spec: `docs/plans/phase-47-async-parallel.md`, Revision 57 ("frozen"); 384 linhas; §13 (ledger A–J) e §14 (status rev 56) concentram o estado, com células de tabela de até 9,6 KB por linha.
- banner (1ª frase): "Partial (runtime stage gate met; increment A landed — derived thread properties + opaque/cancellation effect summaries ...". Linha 3 (rev-history) e linha 4 (status) ~ 20 KB cada.
- designs: `docs/design/typednative_async_parallel_final_design.txt` (§ citados pela spec: §4.1/4.2, §9, §20–§22, §32, §35, §39, §40, §42–§46, §52, §54–§56, §63–§64), plano ad hoc `docs/superpowers/plans/2026-10-04-phase47-channel-safepoint-nodeplan.md` (ver design-*.md).
- código verificado: `crates/runtime-c/src/lib.rs` (GC thread-safe, `tn_parallel_*`, `tn_host_*`), `crates/ty/src/check.rs` (E4704–E4709, E4713–E4715, E4718), `crates/ty/src/meta.rs` (`derive_thread_properties_of`), `crates/analyses/src/mir_parallel.rs`, `crates/analyses/src/alias.rs:FnEffects`, `crates/driver/src/pipeline.rs:~960` (E4701), `crates/driver/src/cli.rs` (`--parallel`), `crates/hir/src/lower.rs:lower_pooled_for`, `crates/codegen-{c,llvm}/src/body.rs`, `crates/resolve/src/stdlib.rs` (`CORE_ATOMIC`, `Shared`).
- testes: `tests/parallel` (47 `.tn`), `crates/runtime-c/tests/{parallel_region,parallel_for,barrier,channel,mutex,rwlock,threadsafe_gc}.rs`, `crates/driver/tests/explain_parallel.rs`, diferenciais em `crates/driver/tests/codegen.rs` (`parallel_*_differential`), 8 `#[test]` em `mir_parallel.rs`.

## 1. Inventário de regras — por incremento

### 1.1 Incrementos (ledger §13)

| Incr. | Regra / entrega | Veredicto | Evidência | Nota |
|---|---|---|---|---|
| A.1 | `ThreadTransferable`/`ThreadShareable` derivados; `@thread_bound`; `@thread_safe` | PARTIAL | `meta.rs:derive_thread_properties_of`; `tests/parallel/{thread_properties,thread_bound_nominal_kinds,arc_thread_properties}.tn` | **derivadas mas nunca aplicadas**: consumidores só `T.ThreadTransferable` (codegen-c `body.rs:1822`); nenhum check de captura (E4702/E4703/E4711 sem emissor). Ver G2 |
| A.2 | resumos `Opaque*` + `CancellationObservable` | OK | `alias.rs:FnEffects.opaque/cancellation_observable`; `mir_parallel.rs` usa; `driver/tests/mir_markers.rs` | spec nomeia `OpaqueMemory/OpaqueIO/OpaqueGlobal`; código usa `opaque{memory,io,global}` (nome divergente, STALE de prosa) |
| B.1 | região possui o slot; `enter(workers)`/`exit` = join | OK | `runtime-c/src/lib.rs:tn_parallel_region_enter/exit`; `runtime-c/tests/parallel_region.rs` | comentário-cabeçalho (lib.rs:366–374: "v1 is the single-thread fallback … concurrent dispatch arrives with the worker pool") **STALE** — o pool já existe abaixo |
| B.2 | plano de nós + dispatch concorrente de nós de `parallel { }` | DEFERRED | spec §14.1; nós ficam inline (`Stmt::ParallelNode` inerte) | decisão de materialização (outline) registrada rev 57; sem código. Dono `runtime`/`driver` |
| C.1 | superfície `parallel { … }` → agenda serial legal | OK | HIR `Stmt::ParallelEnter`, MIR `ParallelEnter/Exit`; `parallel_region_differential` | |
| C.2a | identidade canônica `N<k>` | OK | `Stmt::ParallelNode{canonical_id}`; `tests/parallel/explain_parallel.tn` | |
| C.2b | DAG estático + tabela de arestas | OK | `analyses/mir_parallel.rs:parallel_regions`; 8 `#[test]` | tipo chama-se `NodeEffects`/`ParallelNode`; spec §3/§14 fala `ParallelAccessSummary` (inexistente — STALE) |
| C.2c | `spawn` por escopo; E4704/E4705 | OK | `check.rs:5131,5156`; `spawn_scopes.tn`, `spawn_unscoped.tn`, `task_scope_in_parallel.tn` | ambos `spawn` rodam inline (sem `AsyncSpawn`/`ParallelSpawn` HIR distintos? não verificado → UNVERIFIED) |
| D.1 | `parallel for` serial | OK | `parallel_for_differential` | |
| D.2 | E4701 conflito cross-iteração | OK | `pipeline.rs:971` ← `mir_parallel::iteration_conflicts`; `parallel_for_conflict{,_index,_outer}.tn` | emitido no driver (pós-MIR), não em `ty`; callee de efeito não localizado = conflito conservador |
| D.3 | chunking/`grainsize`, fallback adaptativo | PARTIAL | `runtime-c:tn_parallel_for` chunks = ceil(count/grain); `parallel_for_pooled.tn`, `parallel_for.rs` | **sem fallback adaptativo** (um trabalho minúsculo ainda cria threads: `tn_parallel_for` sempre tenta `tn_parallel_spawn` até `min(capacity,chunks)`); forma `of` (iteração consumindo) nunca é pooled |
| D.4 | iteração consumidora com decomposição de ownership; E4710 | DEFERRED/MISSING | E4710 sem emissor; forma `of` roda serial (spec §14.6) | correto enquanto serial; E4710 precisa existir antes de pooled `of` |
| E.1 | `let local` / `let reduce … with` + E4709 | OK | `check.rs:7034,7053,7109`, `parser/stmt.rs:477`; `parallel_reduce*.tn`, `parallel_local.tn`, `parallel_reduce_operator.tn`, `parallel_reduce_float.tn` | combine legal: saturating/min/max/bitwise; `wrapping_*` `wrapping_reduce.tn` existe (banner antigo dizia aberto) |
| E.2 | E4707 escape de view | OK | `check.rs:12539`; `local_escape.tn`, `reduce_escape.tn`, `region_address_outside.tn` | |
| E.3 | views por slot, dobra em ordem de slot (determinismo) | OK | `hir/lower.rs:lower_pooled_for`, `pooled_cell*`; `Rvalue::ParallelSlot/ParallelWorkers`; `parallel_reduce_pooled_differential` | elemento com `needs_drop` mantém serial (documentado) |
| F.1 | `Atomic<T>` primitivos + ordens; E4714 | OK | `stdlib.rs:CORE_ATOMIC`; `check.rs:7352,7393`; `atomic_*.tn` (9) | só inteiros; "alvo" delegado a E4909 de outra fase |
| F.2 | `compare_exchange` | OK | `tests/parallel/atomic_compare_exchange.tn`; codegen `body.rs` | |
| F.3 | `Shared<T,Policy>` Mutex/RwLock, E4715, E4718 | OK | `stdlib.rs:5180–5201`; `check.rs:12000,12511`; `shared_{stats,rwlock,escape,place_use,policy_unsupported}.tn` | |
| F.4 | `Channel<T>.bounded` (biblioteca) | MISSING | primitivo C `tn_channel_*` e `runtime-c/tests/channel.rs`; nenhuma declaração em `stdlib.rs` | superfície de linguagem ausente; sem diagnóstico para `Channel` (resolução falha como nome desconhecido) |
| F.5 | `Barrier`, `Semaphore` | PARTIAL | só `tn_barrier_wait` (`runtime-c/tests/barrier.rs`) | wrapper de biblioteca ausente |
| G.1 | `sync;` + E4708 | OK | `check.rs:5186`; `parallel_sync.tn`, `sync_outside_region.tn`, `sync_conditional.tn` | |
| G.2 | `spawn`/`task_scope` com E4704/E4705 | OK | acima | |
| H | `ParallelFailure<E>`, aggregation, cancelamento, drop glue; E4712/E4716 | DEFERRED | `rg ParallelFailure` = 0 ocorrências; E4712/E4716 sem emissor | incremento **H** já planejado na spec §13 (owner `mir`/`codegen-*`, depends **D** and **G**, `Not started`); a entrega é essa, não um gap à parte. Só `cancellation.check()` → `CancelCheck` inerte (`cancellation_check.tn`, `cancellation_check_differential`) |
| I.1 | opções `workers/require/grainsize`, E4713 | OK | `check.rs:7174–7214`; `parallel_options*.tn`, `parallel_require_unsatisfiable.tn` | `on:` = E4713 (diagnóstico correto para forma aceita-mas-não-suportada) |
| I.2 | `async`/`await` superfície; E4706 | PARTIAL | `check.rs:6802`; `async_await.tn`, `await_in_parallel.tn` | lowering **inline** (sem suspensão real) — correto como "semântica de suspensão sem concorrência", mas `async` não cede; sem `task_scope` suspensível |
| I.3 | `SystemTopology`/`CoreGroup`/executor | DEFERRED | `check.rs:7206` (só rejeição de `on`) | decisão de spec pendente (spec §14.5) |
| I.4 | pool com threads reais, capacity = min(nproc, 8) | DEVIATES | `runtime-c:tn_host_spawn`, `tn_parallel_ensure_backend` chamado por `tn_parallel_region_enter` e `tn_parallel_for` | spec §1 "No parallel language surface is exposed until those increments land" / §11.1; dispatch é **ligado por padrão** em hosts com threads. Ver G1 |
| J.1 | `--explain-parallel` | OK | `driver/tests/explain_parallel.rs`; `tests/parallel/explain_parallel.tn` | nomes `N<k>`; sem localização |
| J.2 | `--parallel=deterministic` | DEVIATES | `cli.rs:parallel_deterministic` nunca lido fora do CLI (`rg` = só `cli.rs` + 1 teste); doc `cli.rs:36–44` afirma "one participating slot" | flag é no-op e a doc é **falsa** com pool ativo; garantia só por dobra canônica |
| J.3 | fusão/eliminação de join, tracing hooks | MISSING | — | |

### 1.2 Invariantes e regras transversais (§6, §2)

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P47.6.1 | `await` nunca em região CPU; `task_scope` nunca em `parallel` | §6.1 | OK | E4706, E4705 + testes | |
| P47.6.2 | `parallel` pode rodar totalmente serial; DAG preserva interpretação serial | §6.2 | OK | agenda serial + pool só p/ `for` range | |
| P47.6.3 | `parallel for` rejeita conflito; consumidora prova decomposição | §6.3 | PARTIAL | E4701 OK; E4710 ausente | |
| P47.6.4 | `move` ≠ `ThreadTransferable`; props derivadas | §6.4 | PARTIAL | derivadas OK, não impostas (G2) | |
| P47.6.5 | memória ordinária é data-race-free | §6.5 | OK | reverificado 2026-11-26: A47-07 e A47-12 corrigidos; lugares capturados e `Atomic` capturado seguem as regras atuais | |
| P47.6.6 | reduce puro/associativo; determinístico | §6.6 | OK | E4709; dobra em ordem de slot; `parallel_reduce_pooled_differential` | |
| P47.6.7 | `local` = slot-local, sem escape | §6.7 | OK | E4707 | |
| P47.6.8 | `sync` léxico | §6.8 | OK | E4708 | |
| P47.6.9 | cancelamento cooperativo em safepoints obrigatórios | §6.9 | PARTIAL | safepoints de chunk start/end existem (`tn_parallel_chunk_run`/`tn_parallel_run_range` chamam `tn_gc_safepoint`) mas são safepoints **de GC**, não de cancelamento; nada pode cancelar | sem observável |
| P47.6.10 | `spawn` único, dois construtos; filhos não sobrevivem à região | §6.10 | OK | E4704 + execução inline | |
| P47.6.11 | falhas `Result` + agregação canônica | §6.11 | MISSING | incremento H | |
| P47.6.12 | regioes aninhadas herdam o executor; sem pools privados | §6.12 | OK | `tn_parallel_for` roda a regiao inteira no worker corrente quando `tn_parallel_worker >= 0`, sem `tn_parallel_spawn`; um backend contador mostra `spawned=3` (so os helpers da chamada externa) em vez de 27 | `runtime-c/tests/parallel_for.rs:a_nested_region_inherits_the_executor_instead_of_spawning_a_private_pool` |
| P47.6.13 | uma worker correta; modo determinístico | §6.13 | OK | reverificado 2026-11-26: `--parallel=deterministic` forca uma worker (A47-03 corrigido) | |
| P47.6.14 | verifier rejeita lista §52 | §6.14 | OK | fechada em 2026-11-27 (rev 68). Dos 13 itens: E4701, E4702/E4703, E4706, E4707, E4708, mover valor capturado, mover apos consumo E0801 (checker/analyses); **E4712** (saida de cancelamento que vaza ou duplica um drop: o verificador de drops reporta E4712 no bloco de saida) e **E4716** (ids de no fora da ordem canonica; no que inicia depois que outro no da regiao registrou a falha) por `analyses::mir_parallel::verify_regions`; agregacao fora de ordem nao tem verificador proprio (o runtime ordena por indice). Nao representavel: escape de task estruturada (`spawn` e instrucao). Sem alcance: E4710 (consumo com array embutido e E0801); E4711/E4717 sem emissor | testes de MIR escrito a mao em `mir_parallel` e `mir_drops`; `tests/parallel/region_node_after_failure_e4716.tn` |
| P47.1.gate | despacho concorrente só com fundações do runtime thread-safe | §1, §11.1 | OK | reverificado 2026-11-26: registradores callee-saved sao despejados na pilha antes do scan; ver `threadsafe_gc.rs` (-O2, ponteiro nao `volatile`) | `-O1/-O2` aceitos pelo CLI (`cli.rs:353–356`). Ver G1 |
| P47.9.4 | GC seguro sob concorrência (DoD) | §9.4 | UNTESTED | stress com 8 threads em `-O0` | |
| P47.8.diff | diferencial de uma-worker em ambos backends | §8 | OK | `parallel_*_differential` (~15) | |

## 2. Diagnósticos

| Código | Declarado (§) | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E4701 | §7 | `driver/src/pipeline.rs:971` | `parallel_for_conflict{,_index,_outer}.tn`, `parallel_local`, `shared_stats` | OK |
| E4702 | §7 | — | — | declarado, nunca emitido (G2) |
| E4703 | §7 | — | — | declarado, nunca emitido (G2) |
| E4704 | §7 | `check.rs:5156` | `spawn_unscoped.tn` | OK |
| E4705 | §7 | `check.rs:5131` | `task_scope_in_parallel.tn` | OK |
| E4706 | §7 | `check.rs:6802` | `await_in_parallel.tn` | OK |
| E4707 | §7 | `check.rs:12539` | `local_escape`, `reduce_escape` | OK |
| E4708 | §7 | `check.rs:5186` | `sync_outside_region`, `sync_conditional` | OK |
| E4709 | §7 | `check.rs:7034,7053,7109`; `parser/stmt.rs:477` | `parallel_reduce_{operator,float,update}.tn` | OK |
| E4710 | §7 | — | — | declarado, nunca emitido (forma `of` serial) |
| E4711 | §7 | — | — | declarado, nunca emitido (G2) |
| E4712 | §7 | — | — | declarado, nunca emitido (H) |
| E4713 | §7 | `check.rs:7174–7214` | `parallel_options`, `parallel_require_unsatisfiable`, `parallel_option_unsupported` | OK |
| E4714 | §7 | `check.rs:7352,7393` | `atomic_unsupported`, `atomic_bad_order` | OK |
| E4715 | §7 | `check.rs:12511` | `shared_escape`, `shared_place_use` | OK |
| E4716 | §7 | — | — | declarado, nunca emitido |
| E4717 | §7 (perf note) | `--explain-parallel` (formato, sem código) | `explain_parallel.rs` | PARTIAL |
| E4718 | §7 | `check.rs:12000` | `shared_policy_unsupported` | OK |
| (órfãos) | — | `E4909`/`E3505/E3506` etc. de outras fases | — | n/a |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "runtime stage gate met" | PARCIALMENTE FALSA | lock/regiões TLS/STW existem; raízes em registradores não rastreadas (`lib.rs:tn_gc_safepoint` não spilla; `threadsafe_gc.rs:136`) |
| "No parallel language surface is exposed until those increments land" (§1, spec) | FALSA | `parallel`, `parallel for`, `spawn`, `Atomic`, `Shared` expostos |
| "no multi-worker dispatch is exposed yet because increments A–J remain unstarted" (§4 Interface runtime-c) | **FALSA** (STALE) | `tn_parallel_for` despacha; banner §13/§14 diz o contrário |
| §14 "single-slot … changes no code" / `cli.rs` doc `--parallel=deterministic` "one participating slot" | FALSA | pool real (rev 49–50) |
| "`--parallel=deterministic` landed (rev 41)" | PARCIAL | só parsing |
| "B.1 … grant follows the request since rev 46" | verdadeira | `tn_parallel_region_enter` `min(request, capacity)` |
| "D.2 E4701 … disjoint element store accepted" | verdadeira | `parallel_for_index.tn` |
| "rev 56: one node per parallel for region" | verdadeira (não verificado em detalhe) | `explain_parallel.rs:a_pooled_parallel_for_region_is_one_node` |
| "Channel remains" / "Barrier library wrapper pending" | verdadeira | sem decl em `stdlib.rs` |
| `ParallelAccessSummary`/`ConflictResult` (§14 "§39") | STALE | só `NodeEffects`/`ConflictResult` |

## 4. Design ↔ spec

- Lacuna de spec: a spec não define o modelo de dados real dos pontos hoje implementados (`PooledView`, `Rvalue::ParallelSlot/ParallelWorkers/EnvAddr`, `tn_parallel_for` ABI de closure-pair). Estão só na prosa do ledger.
- Contradição interna spec↔spec: §1/§4 dizem "nenhum despacho multi-worker exposto"; §13/§14 documentam pool real (revs 49–55).
- Decisões OPEN (§12): (a) lowering de async; código assume **inline** (sem suspensão) — resposta de fato já assumida; (b) builder de executor: sem código; (c) trace/replay: nada; (d) `ParallelExecutionStats`: nada. §12 item 4 (anonymous record) "Verified rev 42" já narra estado, não decisão.
- design §46 permite agenda serial; consequência legítima. O que o design **não** autoriza (e a spec §11.1 congela) é despacho concorrente sem fundações; ver G1.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | §3 descreve `Hir*`/`ParallelAccessSummary` aspiracionais; reais: `ParallelNode`, `NodeEffects`, `PooledView`, nós `Rvalue::*` |
| algoritmo por pass | 1 | dobra de reducer, cálculo de `tn_parallel_workers` e política de chunk só no ledger; algoritmo de aresta em §3 de forma resumida |
| exemplo trabalhado | 0 | nenhum; exemplos só no design |
| tabela de erros | 1 | E4702/3/10/11/12/16 sem emissor nem plano |
| interfaces entre estágios | 1 | §4 por consumidor, sem pré/pós-condição; interface runtime↔codegen (`tn_parallel_for(count, grain, closure)`) fora da seção |
| critérios de aceite | 1 | DoD §9 refere "design §64"; sem mapa regra→teste; DoD 4 ("GC safe … sherpa") sem métrica |

## 6. Gaps candidatos

| Gap | Classe | Regra(s) | Sev. | Dono |
|---|---|---|---|---|
| G1 despacho multi-thread **ligado por padrão** (`tn_parallel_ensure_backend` instala `tn_host_spawn`, capacity ≤ 8) sem gate/opt-in, enquanto o GC não escaneia raízes em registradores; com `-O1/-O2` uma raiz só em registrador de um mutator parked/colector pode ser liberada (use-after-free) | impl-defect | P47.1.gate, P47.9.4 | **alta** | `runtime-c` (`tn_gc_safepoint`, `tn_gc_mark_and_sweep`), `driver` (gate) |
| G2 `ThreadTransferable/Shareable` nunca impostas: valor `@thread_bound` (ou ponteiro cru) capturado por corpo `parallel for` pooled cruza threads sem E4702/E4703/E4711 | impl-defect | A.1, P47.6.4, E4702/3/11 | **alta** | `ty` (captura de closure outlined), `hir/lower_pooled_for` |
| (**fechado**, A47-03) `--parallel=deterministic` era no-op e a doc do CLI afirmava "um slot" enquanto o pool real pode ter varios. Agora `tn run --parallel=deterministic` injeta `TN_PARALLEL_WORKERS=1` no processo filho (`link::run_executable` recebe o ambiente, `pipeline::run_environment` decide), o runtime honra exatamente esse override (`an_explicit_one_worker_override_is_honored`: capacity=1, workers=1) e a doc do CLI/usage diz que o default ja e serial so porque o despacho concorrente e opt-in, e que a flag o sobrepoe | impl-defect | J.2, P47.6.13 | media | driver, runtime-c |
| G4 pools aninhados criam threads privados (≤ 8^n) em vez de herdar executor | impl-defect | P47.6.12 | média | `runtime-c:tn_parallel_for` |
| G5 sem fallback adaptativo/serial para trabalho pequeno (cria threads sempre que `chunks>1`) | perf | D.3 | baixa | `runtime-c` |
| G6 comentários/banners STALE: `lib.rs:366–374`, `cli.rs:36–44`, spec §1/§4 ("no multi-worker dispatch"), `ParallelAccessSummary` | spec-defect | — | média | docs/restruturação |
| G7 corpo outlined não aparece no DAG (`--explain-parallel`), by-ref arg em captura lê cópia | impl-defect | P47.6.5 | média | Fase 23 (place refinement) |
| G8 `Channel`/`Barrier`/`Semaphore` sem superfície; uso → "unresolved name" genérico | impl-defect | F.4, F.5 | baixa | `resolve/stdlib`, runtime |
| G10 E4702/3/10/11/12/16 declarados e nunca emitidos | spec-defect | §7 | média | spec 47 |
| G11 teste de GC concorrente só em `-O0` com acesso `volatile` | test-missing | P47.9.4 | média | verificado 2026-11-01 (stale): `crates/runtime-c/tests/threadsafe_gc.rs::concurrent_gc_stress_preserves_register_roots_at_o2` roda o stress concorrente a **-O2** justamente com um ponteiro `live` **não-`volatile`** (o registro que o otimizador escolhe), e `gc_spills_callee_saved_registers_before_scanning` cobre o caso single-thread a -O2; ambos passam |
| G12 `parallel { }` com saída antecipada (`return`/`break`/`continue` no corpo) pula o `ParallelExit`: o `ParallelEnter` fica no `bb0` e o `ParallelExit` só no caminho normal, então o `return` vaza o frame de `tn_parallel_region_enter` (o mesmo formato do A21-01, que a RC-06 fechou para `region {}`). Reproduzido: `parallel { if (c) { return 1; } }` — o MIR mostra o `ParallelEnter` sem `ParallelExit` no bloco do `return` | impl-defect | P47.6.5 | **alta** (aceita e vaza) | `mir/lower.rs` (o `exit_regions_from` do RC-06, estendido ao construto `parallel`) |
| G13 o corpo outlined de um `parallel for`/closure pooled não aparece como nó próprio no DAG de `--explain-parallel` (só `N0`, sem o corpo) | impl-defect | P47.6.5 | média | `driver`/`analyses` (explain-parallel) |
| G14 `--explain-parallel` mostra os acessos indexados como vazios: `parallel { items[0] = 4; print(items[0]); }` dá `N0` e `N1` sem lugares e `edges: 0`. Causa provável: o modelo de span de acesso usa o intervalo de vida do temporário do inicializador em vez do da ligação; pode explicar também os rótulos `read items` nos nós `counters` de `tests/parallel/explain_parallel.tn` (região 1). Sem probe: o texto do DAG não é observável pelos tipos de probe (`check`/`run-c`/`run-llvm`) — **corrigido 2026-10-27 (A47-13)**: a causa era a ausência de declaração de acesso para um índice direto (o inicializador da ligação não é um lugar), não o span do temporário; `direct_index_spans` registra um lugar por instrução para `Rvalue::Index`/`IndexSet` e para um receptor indexado (`AccessIndexRef`), e `NodeBuild.points` substitui o intervalo lexicográfico `[first,last]` (o walk por CFG do `parallel for` incluía a continuação). O exemplo agora mostra `write items`/`read items` e `edges: 1`; `counters[...]` mostra `write counters[0]`/`write counters[1]` (o índice literal faz parte do lugar, então `counters[0]` e `counters[1]` ficam independentes). Fica a sobre-aproximação registrada: uma ligação loop-carried ainda é atribuída a regiões irmãs (`read items` na região 1), som, não defeito de lugares. | impl-defect | P47.6.5 | média | `analyses` (explain-parallel, span de acesso) |
| (**fechado**, A47-14) `return` dentro do corpo de um `parallel for` (pooled) nao tinha semantica: `return;` agia como `continue` e `return valor;` falhava no codegen com E9003. Agora e **E4719** no checker (`parallel_for_base` em `check/stmt.rs`; um corpo de funcao/closure o zera; um `return` em `parallel { }` e um `break` de laco aninhado nao sao afetados); fixtures tests/parallel/parallel_for_return_e4719.tn, parallel_for_return_value_e4719.tn, parallel_for_break_e4719.tn, parallel_for_continue_inner_break.tn; probe A47-14 prints:99 -> rejects:E4719 | impl-defect | P47.6.11 | **alta** | `ty/check` |
| (**fechado**, A47-15) `continue` diretamente no corpo de um `parallel for` pooled era aceito e ignorado (lowering sem laço alvo, o MIR o descartava), entao o resto da iteracao rodava. O HIR agora o baixa como retorno do corpo outlined (`loop_stack` vazio em `StmtKind::Continue`); fixture tests/parallel/parallel_for_continue_inner_break.tn (30 com 1 e 4 workers); probe A47-15 prints:6 -> prints:5 | impl-defect | P47.6.11 | **alta** | `hir/lower` |
| (**fechado**, A47-16) a chamada de uma closure escrita dentro do corpo de um `parallel for` é julgada "indirect or dynamic call" com escrita carregada entre iterações (E4701) quando o laço percorre um array (agenda serial), enquanto o mesmo corpo sobre um intervalo (agenda pooled) é aceito; a closure é local à iteração e não toca nada fora dela. `parallel_dispatch_parity` compara o veredito de cada fixture de tests/parallel nas duas agendas, `iteration_conflicts` resolve agora o alvo da closure (`closure_call_targets`): se todos os alvos são conhecidos, não tocam o ambiente por referência e os efeitos não escrevem estado, a chamada não é conflito; um alvo desconhecido ou uma chamada dinâmica seguem conservadores. Fixture `tests/parallel/parallel_for_closure_call.tn`; probe `accepts` | impl-defect | P47.6.5 | média | `analyses` (`mir_parallel`, efeito de chamada indireta) |
| (**fechado**, A47-17) `try e else return` no corpo de um `parallel for` perdia o erro em silêncio: o residual é um `return` de função e o corpo é outlined, então a iteração terminava e o laço seguia (`013ok` para uma falha na iteração 2). Agora é **E4719** (`ElseResidual::Return` em `check_try_residual`) até a H1 lhe dar o significado de falha da iteração; fixture tests/parallel/parallel_for_try_else_return_e4719.tn; probe A47-17 prints:013ok -> rejects:E4719 | impl-defect | P47.6.11 | **alta** | `ty/check` |
| (**fechado**, A47-18) uma chamada a uma função comum que só lê os próprios parâmetros (`plain(x)`) dentro do corpo de um `parallel for` de agenda serial era E4701 ("escreve a chamada carregada entre iterações"): `NodeEffects::unlocalized` contava `reads` como estado tocado. A verificação de conflito entre iterações pergunta agora `NodeEffects::may_write` (opaco, cancelável ou `modifies`/`storage` não vazio); o DAG de regiões segue usando `unlocalized`. Fixtures `tests/parallel/parallel_for_expression_failure.tn`, `parallel_for_cancellation.tn` e `parallel_region_failure.tn` voltaram para `tests/parallel` (o `parallel_dispatch_parity` as aceita nas duas agendas); probe A47-18 rejects:E4701 -> accepts | impl-defect | P47.6.5 | baixa | `analyses` (`mir_parallel`, `call_may_write_anything`) |
| (**fechado**, A47-19) o resumo de efeitos de uma função (`alias.rs::summarize_body`) atribuía um efeito a um parâmetro só quando o local tocado era o próprio parâmetro, então uma escrita feita por uma view `let write v = w.p; v.a = 7;` ou por um argumento ligado por referência (`incb(w.p)`) se perdia (`--emit-alias`: `viaview` só `reads p0`, sem `modifies`): o corpo de um `parallel for` de agenda serial que chamava `viaview(write w)` era aceito, enquanto a escrita direta era E4701. `param_origins` segue `AccessRef`/`AccessIndexRef` desde cada parâmetro (com o caminho de campos) e as escritas, leituras de campo e a tradução dos efeitos do callee passam a usar o lugar do parâmetro (o caminho do callee é concatenado ao do argumento). Probe A47-19 accepts -> rejects:E4701 | impl-defect | P47.6.5 | média | `analyses` (`alias`) |

## 7. Dados de conversão para o formato v2

- Mover para `docs/status/phase-47.md`: linhas 3–4 (rev-history 1–57, Implementation status), §1 "Runtime gate status (2026-09-25, T-G13)", §4 bullet "To runtime-c (GC)" trecho "Landed in phase-18 rev 5…", §13 inteiro (ledger, 60+ KB de prosa de status) e §14 inteiro (já é status). Manter na spec: §13 só as colunas Incr./Escopo/Owner/Trigger, com `Status` → link.
- Mapa de código p/ não-OK:
  - G2: `ty/check.rs` (captura de closure) + `hir/lower.rs:lower_pooled_for` — consultar `ty::derive_thread_properties_of` por capturada; emitir E4702 (transferable) / E4703 (shareable p/ `read` concorrente).
  - G1: `runtime-c/src/lib.rs:tn_gc_safepoint`, `tn_gc_mark_and_sweep` — spill de registradores (`__builtin_unwind_init()` / `setjmp`) antes de `saved_sp`/`sp`; e um gate de ativação em `tn_parallel_ensure_backend`.
  - H: precisa novos tipos MIR `NodeState`, `ParallelFailure<E>` em `stdlib.rs`; ponto de safepoint em `tn_parallel_chunk_run`.
  - F.4/F.5: declarar `Channel<T>`, `Barrier` em `stdlib.rs` sobre `tn_channel_*`/`tn_barrier_wait` (primitivos prontos).
- Exemplo trabalhado sugerido: `tests/parallel/parallel_reduce_pooled.tn` → `lower_pooled_for` (`Stmt::ParallelFor`, `PooledView`) → MIR (`ParallelWorkers`, `ParallelSlot`, `EnvAddr`) → `tn_parallel_for` em C/LLVM; verificável nos símbolos acima.
- Incógnitas: (a) o que exatamente o gate "fundações do runtime" exige sobre raízes em registradores (spike com `-O2`); (b) design do plano de nós (outline) vs verifier §52; (c) ABI de cancelamento em `tn_parallel_chunk_run`.

## Resumo (contagens)

OK 26 · UNTESTED 1 · PARTIAL 11 · MISSING 3 · DEVIATES 3 · STALE 0 (vários itens STALE embutidos nas notas/§3) · DEFERRED 4 · UNVERIFIED 2 (total ≈ 50 linhas).
