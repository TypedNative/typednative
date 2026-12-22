# Auditoria de design — `docs/design/design-adjust.md` (seções das fases 16–21 e 29)

Escopo: apenas as seções do design que pertencem às fases 16, 17, 18, 19, 20, 21 e 29 (o auditor G3 cobre as seções das fases 09–15). Destino por decisão: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`. Evidências nos relatórios `phase-16.md` … `phase-29.md`. Fontes de precedência: planos > design (AGENTS.md).

## 1. Seções do design e destino

| Seção do design (linhas) | Decisão / afirmação | Destino | Observação / conflito |
|---|---|---|---|
| §3 Decisões MVP (l.76-112): "GC: tracing, non-moving, stop-the-world, mark-and-sweep" | GC base | adotada→P18.11.1 | implementado (`runtime-c::GC_RUNTIME`) |
| §3: "Roots GC: conservative stack/register scanning" | roots conservativos | adotada→P18.5.4a; **registradores**: P18.5.4b MISSING | design diz "stack/register"; implementação só varre pilha, sem spill; o banner da Phase 18 minimiza como "very low thresholds" |
| §3: "Heap GC: tracing preciso via type metadata" | heap preciso | adotada→P18.5.5a-e | `Ptr<T>`/`NonNull<T>` fora do trace (P18.5.5f) |
| §3: "GC fallback permitido no modo padrão" | fallback | adotada→P19.5.1 | só 2 gatilhos reais (closure escapante, handle owner) |
| §3: "Strict memory: `--strict-memory`" | flag | adotada→P20.5.3 | cobertura de "GC implícito" parcial (P20.6.1) |
| §3: "Managed opt-in: keyword `managed` reservado" | keyword | adotada→P20.5.1 | `managed` é rótulo: codegen não consome `LocalDecl.storage` |
| §3: "Regions: após owned heap/GC básico" | ordem | adotada→Phase 21 | implementada como região dinâmica (modelo ≠ `Heap+Region(RegionId)`) |
| §3: "ARC fora do MVP" | — | adotada | `Rc`/`Arc` existem via biblioteca (Phase 50), sem conflito com a decisão de runtime |
| §3: "Panic: abort inicialmente"; §22; §21 "Sem unwind no MVP" | panic=abort | adotada→P16.5.7 (UNVERIFIED teste) | `tn_default_abort` existe; sem teste de "drops não rodam" |
| §14 Storage: Location `stack|heap|static`; combinações `Stack+Local`, `Heap+Owned`, `Heap+Region`, `Heap+Traced`, `Static+Static` | modelo de storage | adotada→Phase 15 (parcial) | `mir_storage::Location` só `Stack`/`Heap`; `Lifetime` só `Local/Owned/Traced`; **`Region` e `Static` ausentes** (banner Phase 21 admite Region; Static não declarado em Phase 19/20) |
| §14 "Possível futuro: reference-counted" | — | aberta | |
| §15 `managed` é constraint de Storage, não tipo; `Managed<T>` não | semântica | adotada→P20.5.1; rejeição de `Managed<T>` sem teste (P20.6.3) | |
| §15 "ordem sintática de `let managed read x` ainda pode mudar" | ordem | aberta → fixada na Phase 20 §5.2 | Phase 20 exige Note N2002 para a ordem não canônica; código aceita sem nota (P20.5.2b) |
| §16 GC fallback — nota "`state` escapes through returned closure; selected storage: Heap + Traced" | formato da nota | adotada→P19.5.2 (DEVIATES) | texto emitido genérico (`report.rs:50`), sem nomear closure/escape |
| §16 Strict memory proíbe fallback GC implícito | strict | adotada→P20.5.3 | forma-fonte "string template/GC runtime" aceita sob strict (P20.6.1) |
| §17 GC inicial: mark-and-sweep, non-moving, STW, roots conservativos, heap preciso | resumo | adotada→Phase 18 | rev 5 acrescenta multi-thread (supera "single-threaded MVP") |
| §18 Root model: stack/registers conservadores, falso positivo aceitável | roots | adotada→P18.5.4; P18.11.6 | registradores: ver acima |
| §18 Managed heap: `TypeMetadata<Node>{size, alignment, traced_fields[offsets]}` | metadados | superada por Phase 18 §3 (`TypeDesc` com `trace` função) e pela implementação (`tn_typedesc{size,align,trace(payload,size,marker)}`) | `traced_fields` como lista de offsets não existe; trace é função gerada (`emit_trace_value`) |
| §19 Managed → Local: promover / copiar / rejeitar | boundary | adotada→P19.5.3 (a/b DEFERRED, c DEVIATES→E1501) | Phase 19 usa E1901; implementação usa E1501 (Phase 15) |
| §19 "Em `--strict-memory`, promoção implícita pode ser proibida" | strict×promoção | adotada→P20.5.5d (DEFERRED) | sem promoção implementada; vacuamente verdadeiro |
| §20 Storage Analysis (stack vs heap; local/owned/traced; escapes; managed/local; promoções; `--explain-memory`) | responsabilidades | adotada parcialmente→P19/P20 | "promoções" sem rewriting; `--explain-memory` OK (`report::explain_storage`) |
| §44 MIR de exemplo com `StorageLive`/`Drop`/`StorageDead` | forma do MIR | superada | MIR real: `Drop` nunca produzido por lowering (só `DropIfFlag` por elaboração); `StorageLive/Dead` são aceitos por backends mas não são construídos (`mir_drops.rs` só `DropIfFlag`); drops só antes de `Return` |
| §47 MIR verifier deve validar: use-after-move, double drop, dangling access, conflitos, access ativo durante move, **managed/local inválido**, **drop obligation inválida**, merge de ownership por CFG, pattern payload | verifier | adotada parcial | `mir_drops::verify_with` é por-bloco (P16.5.8a-c); falta drop-of-uninit/ordem (P16.5.8d,e); managed/local = E1501 só frame-slice certo; "merge de ownership por CFG" não verificado em MIR |
| §48 Backend C de bootstrap, nunca AST→C, "não deve carregar semântica" | backend | adotada | **tensão**: o backend C carrega política (drop glue, regiões `tn_alloc_desc` dinâmicas, `tn_dealloc` nop) — mesma lógica duplicada em C e LLVM (`emit_drop_value`) |
| §49 LLVM backend principal | — | adotada | GC alloca model quebra em `-O1+` (P18.5.7c) |
| §50 MLIR fora do MVP | — | adotada→P29.5.8 (DEFERRED) | |
| §52 Roadmap Fase 16 "Owned Heap: allocation; deterministic free; drop" | entrega | adotada→Phase 16 PARTIAL | **deterministic free não entregue** (`tn_dealloc` nop; GC fallback) |
| §52 Fase 17 "Closures" | — | adotada→Phase 17 | destrutores de valores capturados não rodam (P17.6.6) |
| §52 Fase 18 "GC non-moving: conservative roots; precise heap metadata; mark; sweep; safe points" | — | adotada→Phase 18 | sem raízes globais, sem free list |
| §52 Fase 19 / Fase 20 | fallback / managed+strict | adotada→Phases 19/20 | ver acima |
| §52 Fase 21 "Regions/Arenas: RegionId; bulk lifetime; region escape validation" | — | adotada→Phase 21 PARTIAL | `RegionId` MISSING; escape validation local-based |
| §52 Fase 26 (hoje Phase 29): "formatter; LSP; profiler; optimizations; MLIR se necessário" | tooling | superada por Phase 29 (rev 4, Deferred) + renumeração | formatter existe mas perde comentários (P29.5.1a) |

## 2. Conflitos / lacunas de design (não reescrever o design)

1. **Registradores como raízes (§3, §17, §18)**: o design afirma "stack/register scan"; a Phase 18 §5.4 exige spill/`setjmp`; o código não o faz. Conflito design/plano ↔ código (plano vence → impl-defect, severidade alta).
2. **Storage = `Heap+Region` (§14)** vs. runtime com região dinâmica por extensão de execução: o design nunca decide se região é lexical por site de alocação ou dinâmica. Decisão aberta que o código já assume (dinâmica).
3. **`Static+Static` (§14)** sem dono em fases 15–21.
4. **Backend C "sem semântica" (§48)** vs. implementação: política de drop/região vive no backend; decisão de design aberta (centralizar em MIR).
5. **MIR verifier §47** lista "merge de ownership por CFG" e "dangling access": sem verificação MIR-nível para drops (por bloco).
6. **`panic → abort` (§22)**: sem teste afirmando que drops/destrutores não rodam.
