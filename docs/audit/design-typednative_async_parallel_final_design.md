# Auditoria de design — `typednative_async_parallel_final_design.txt` (Async, Concurrency & CPU Parallelism)

Spec destino: `docs/plans/phase-47-async-parallel.md` (rev 57); regras/incrementos em `docs/audit/phase-47.md`. O design tem 65 seções; a spec cita "design §64 core invariants" como congeladas. Destinos: `adotada→<regra>` | `superada` | `não adotada` | `aberta`.

## 1. Seções do design

| § | Decisão | Destino | Observação / conflito |
|---|---|---|---|
| 1–2 | async = suspensão; parallel = CPU; superfície | adotada→P47 §1/§2 | superfície lexical existe (`async`, `await`, `task_scope`, `spawn`, `parallel`, `parallel for`, `sync`, `let local/reduce`) |
| 3 | Async | parcial→P47.I.2 | `async`/`await` com lowering **inline** (sem coroutine); decisão de lowering em aberto (spec §12) |
| 4 / 4.1 / 4.2 | `task_scope`, resolução de `spawn`, ban de aninhamento | adotada→E4704/E4705 | `spawn_scopes.tn`, `task_scope_in_parallel.tn` |
| 5 | `parallel` como controle de fluxo | adotada→C.1 | agenda serial legal |
| 6 | Opções `workers/on/require/grainsize` | parcial→E4713 | `on:` = E4713 até existir modelo de colocação |
| 7 | Semântica de DAG estático | adotada→C.2b | `analyses/mir_parallel.rs` |
| 8 | Resumos de acesso do nó | adotada com **nome divergente** | design/spec `ParallelAccessSummary`; código `NodeEffects` |
| 9 | Regras de dependência | adotada→C.2b | unit tests (8) |
| 10 | Efeitos opacos e `trusted` | adotada→A.2 | `FnEffects.opaque{memory,io,global}` (`alias.rs`); refino de FFI = Fase 49 |
| 11 | Trabalho dinâmico | adotada→G | `spawn` inline |
| 12–13 | `parallel for`, conflitos cross-iteração | adotada→D.1/D.2 (E4701) | emitido no driver pós-MIR |
| 14 | Escrita disjunta | adotada→D.2 | `parallel_for_index.tn` |
| 15 | `move` em iteração paralela (decomposição de ownership) | **aberta/DEFERRED** | forma `of` serial; E4710 sem emissor |
| 16–17 | Granularidade adaptativa; `grainsize` | parcial | `grainsize` OK; fallback adaptativo **ausente** (sempre cria até `min(capacity,chunks)` threads) |
| 18–19 | Leitura compartilhada; estado mutável compartilhado | adotada→F.3 | `Shared<T, Mutex|RwLock>` |
| 20 | Atomics | adotada→F.1/F.2 | inteiros; ordens |
| 21 / 21.1 / 21.2 | Reduções; aritmética com trap não associativa; determinismo | adotada→E.1/E.3, E4709 | OK; `wrapping_*` em `wrapping_reduce.tn` |
| 22 | Reduções FP | adotada→E4709 (FP rejeitado); política relaxada **aberta** | spec §12 |
| 23 | Estado local de região | adotada→E.1/E.2 (E4707) | OK |
| 24 | `sync` | adotada→G.1 (E4708) | OK |
| 25 | Algoritmos persistentes | **não adotada/aberta** | sem spec/código |
| 26 | Channels | parcial (runtime-only) | `tn_channel_*` + `runtime-c/tests/channel.rs`; sem superfície |
| 27 | Async + parallel juntos | parcial | `await` em parallel = E4706; `task_scope` suspensível ausente |
| 28–29 | Propriedades de thread; por que `move` não basta | adotada→A.1 | **derivadas, nunca impostas** (E4702/E4703 sem emissor) |
| 30 | Pinning e threads | **UNVERIFIED** | sem verificação de `Pinned`/`FixedAddress` cruzando o pool |
| 31 | Estratégia de lifetime ≠ thread safety | adotada (princípio) | — |
| 32 | Modelo de memória (happens-before) | parcial | join do pool via `tn_parallel_join` + `done` acq/rel; locks/atomics com ordens; sem documento normativo no código |
| 33–34 | Erros recuperáveis; propagação de falha | **não adotada** | incremento H ausente |
| 35 / 35.1 / 35.2 / 35.3 | Cancelamento cooperativo; safepoints; check explícito; não é rollback | parcial | safepoints de **GC** em chunk start/end; `cancellation.check()` → `CancelCheck` inerte (sem runtime de cancelamento) |
| 36–39 | Falhas simultâneas, ordem canônica, `parallel for` failure, `Result<T,ParallelFailure<E>>` | **não adotada** | H |
| 40 | Depuração determinística | parcial | `--parallel=deterministic` no-op (phase-47 G3) |
| 41 | Trace/replay | **não adotada/aberta** | futuro |
| 42 | Paralelismo aninhado (herda executor) | parcial/DEVIATES | pool aninhado cria threads privados |
| 43–45 | Executor, topologia, `CoreGroup`/colocação | **não adotada** | `SystemTopology`/`CoreGroup` apenas citados em `check.rs:7206` para E4713 |
| 46 | Fallback single-thread | adotada→B.1/I.4 | `tn_host_capacity` → 1 em alvos sem threads |
| 47 | Integração ECS (biblioteca) | adotada (princípio) | sem código de compilador ECS (verificado: nenhum branch ECS) |
| 48 | SIMD | **não adotada** | sem spec dedicada |
| 49 | HIR (`HirParallelRegion`…) | adotada→nomes diferentes | `Stmt::ParallelEnter/ParallelNode/ParallelFor`, `Expr::Closure` outlined; sem `HirSpawn` distinto de scopes confirmado (UNVERIFIED) |
| 50 | MIR (`ParallelRegionBegin/Node/Edge/Join/Phase/For/Local/Reduction/CancelCheck`) | adotada parcial | existem `ParallelEnter/Exit/Node`, `CancelCheck`, `ParallelSlot/Workers`, `EnvAddr`; **sem** `ParallelEdge` (DAG é side-table), `ParallelJoin` (join = `Exit`), `ParallelLocal/Reduction` (pooled views em HIR) — design diz "Do not lower immediately to opaque runtime calls"; `tn_parallel_for` é chamada runtime direta |
| 51 | Pipeline de análise | parcial | captura paralela (validação de threads) ausente (ver G2 phase-47) |
| 52 | Verifier MIR (13 itens) | parcial | cobertos: conflito (E4701), escape de view (E4707), await (E4706), sync (E4708), task escape (E4704/5); **ausentes**: capture cross-thread (E4711), decomposição de ownership (E4710), drop em cancelamento (E4712), relocação Pinned, ordem de nós / agregação (E4716) |
| 53 | Ciclo de vida de nó/região | **não adotada** | sem estados no runtime |
| 54 | Diagnósticos (exemplos) | adotada em substância | E4701 sugere reduce/Atomic/Shared; `@thread_bound` citation (E4702) ausente; `static width 1` (E4717) via `--explain-parallel` |
| 55 | Ferramenta `--explain-parallel` | adotada→J.1 | `driver/tests/explain_parallel.rs`; sem localizações/nome de fonte |
| 56 | Ideias rejeitadas (`shared` qualifier, `spawn_workers`, barreira condicional) | adotada | `Barrier` runtime pronto; spec §8 pede compile-fail dos "§56 rejected forms" — **sem testes** dessas formas |
| 57–62 | Exemplos finais | parcial | fixtures cobrem DAG, data-parallel, reduce, local, shared stats; **falha (§62) ausente** |
| 63 | Ordem de implementação | adotada→P47 §5 | |
| 64 | Invariantes | adotada→P47 §6 | itens 6.4/6.5/6.12 com desvios (phase-47) |
| 65 | Declaração final | — | — |

## 2. Plano ad hoc `docs/superpowers/plans/2026-10-04-phase47-channel-safepoint-nodeplan.md`

Natureza: plano de execução de agente (3 tarefas), não normativo. Status declarado "Done".

| Item | Afirmação | Veredicto | Evidência |
|---|---|---|---|
| Task 1 | stress de canal limitado: 2 testes em `crates/runtime-c/tests/channel.rs` | verdadeira | `channel.rs:256` `the_channel_preserves_every_element_across_blocking_peers`, `:268` `blocking_peers_survive_a_forced_collection` |
| Task 2 | `tn_gc_safepoint()` em `tn_parallel_chunk_run`/`tn_parallel_run_range` | verdadeira (nº de linha STALE) | `runtime-c/src/lib.rs` ~544–562; plano cita 551/553, 564/566 e `lib.rs:787-865` p/ `tn_channel_*` (hoje 825–870) |
| Task 2 | "no observable change" | verdadeira p/ valores; **mas** o safepoint é de GC, não de cancelamento (ver phase-47 P47.6.9) | — |
| Task 3 | decisão rev 57 (outline por nó, DAG roteado ao driver, `BackendInputs`) | verdadeira (registro) | `docs/plans/CHANGELOG.md:107` entrada "phase-47 rev 57"; `phase-47` banner Revision 57; **sem código** |
| baseline | "935/935 `.tn`" | STALE | linha de base atual da auditoria: 966/0 |
| escopo | "No surface exposure" | verdadeira p/ este plano | mas a superfície de pool já existia (rev 49–55): o plano herda a premissa errada de que só primitivos de runtime foram tocados |

Observação: o plano **não** reabre nem corrige o gate de GC (raízes em registradores). O plano usa `-O0`/`volatile` nos stress tests de canal (mesmo padrão de `threadsafe_gc.rs`).
