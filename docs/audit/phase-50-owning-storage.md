# Auditoria — Phase 50, área D: armazenamento próprio (§5: allocator, UniquePtr, Rc/Weak, Arc/ArcWeak, Array, String/StringSlice, Map/Set, tabelas §5.9)

Spec: §5.1–§5.9 (linhas 490–819), §9.1–§9.5 itens P50-07/P50-08, §8.4 P50-07-R1…R6, P50-I4-R1…R3.
Código (`crates/resolve/src/stdlib.rs`): `ALLOC_ALLOCATOR` l.919, `ALLOC_UNIQUE` l.1100, `ALLOC_RC` l.1192, `ALLOC_ARC` l.1396, `ALLOC_ARRAY` l.1617, `ALLOC_STRING` l.1947, `ALLOC_COLLECTIONS` l.2382; runtime `crates/runtime-c/src/lib.rs:781-790` (`tn_default_alloc/dealloc/memcpy/abort`), `lib.rs:644-661` (`tn_alloc_checked_desc`, alocação "region-aware"); MIR/codegen para drop/relocate (não auditado em profundidade).
Testes `.tn`: `tests/layers/{alloc_allocator_surface,alloc_layout_validation,alloc_reallocate_default,alloc_unique_ptr,alloc_string_slice,alloc_v1_collection_names,alloc_deferred_collection,core_array*,core_arc,core_rc_arc_get_mut,core_string*,core_collections_{map,set,key_bound},rc_weak_upgrade,sync_shared_type}.tn`, `tests/parallel/arc_thread_properties.tn`, `tests/arrays/*` (Phase 54, ~40). Testes Rust: `crates/driver/tests/codegen.rs` `phase50_unique_ptr_{,try_with_allocator_,default_constructors_}differential` (l.9366/9530/9694), `phase50_owning_{string,array}_differential`, `rc_weak_*`, `arc_weak_*`, `rc_arc_get_mut_view_differential`, `collections_{map,set}_differential`, `allocator_handle_roundtrip_on_both_backends`, `alloc_layout_validation_on_both_backends`.
Sondas: g1 (região), s1/s4 (campos públicos), th1–th3 (thread), d1–d3 (move, bound, Map/Array/String).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P50.5.1.1 | `Layout{size,align}` (`usize`), `Layout.of/new/array`; `new` rejeita align 0/não-potência-de-2 | §5.1 | PARTIAL | `stdlib.rs:ALLOC_ALLOCATOR extend Layout`; `alloc_layout_validation.tn`; sonda s2: `alloc.allocator.Layout(0, 3)` (literal) **aceito fora de `trusted`** | validação contornável: campos/construtor públicos |
| P50.5.1.2 | `Layout.array<T>(n)`: `SizeOverflow` em overflow; `n==0` válido | §5.1/§5.9 | OK | `ALLOC_ALLOCATOR` (`total / count != size`); `layout_of_array_on_both_backends` | |
| P50.5.1.3 | `AllocError` = `OutOfMemory`/`SizeOverflow`/`InvalidLayout` | §5.1 | OK | `ALLOC_ALLOCATOR` enum | |
| P50.5.1.4 | `Allocator`/`ThreadSafeAllocator` object-safe; `reallocate` método default | §5.1 | OK | `alloc_allocator_surface.tn`, `alloc_reallocate_default.tn`, `alloc_interface_parts.tn` | |
| P50.5.1.5 | `DefaultAllocator implements ThreadSafeAllocator`, runtime-supplied; falha = `Err(OutOfMemory)` | §5.1 | PARTIAL | `stdlib.rs` `DefaultAllocator`; `runtime-c/lib.rs:781`. `tn_default_dealloc(void*p){(void)p;}` é **no-op** (comentário: "currently reclaims nothing"); `tn_default_alloc` devolve 0 só se `malloc` falhar (`tn_gc_alloc_desc`, `lib.rs:309-316`), então `Err(OutOfMemory)` é alcançável, mas o ramo de região (`lib.rs:648-653`) usa `malloc` sem checar NULL | deallocate "exato" é vacuamente verdadeiro com o default; reclamação é do GC (R2 "remaining") |
| P50.5.1.6 | Capacidade armazenada, não-owning, não-GC-traced (`AllocatorHandle{data,itable}` crus) | §5.1/P50-07-R1 | OK | `ALLOC_ALLOCATOR` `AllocatorHandle`, `erase_allocator`; `allocator_handle_roundtrip_on_both_backends` | `UniquePtr.new` apaga a capacidade de um **local** (`let write a = DefaultAllocator()`), cujo endereço é guardado; só inofensivo porque é ZST |
| P50.5.1.7 | **O owner nunca desaloca por outra via que a capacidade armazenada; nada é "roteado por global"** | §5.1, §9.5#16 | DEVIATES (na prática) | `tn_default_alloc` → `tn_alloc_checked_desc`: se `tn_current_region` ativo, **malloc no arena da região, liberado na saída da região** (`runtime-c/lib.rs:644-657`). Sonda g1: `UniquePtr<i32>.new(41)` criado dentro de `region { }` e movido para fora → `print(keep.deref())` imprime `-590566912` (use-after-free) | **aceita silenciosamente, miscompila**; E2101 (região) não dispara; ver G-D1 |
| P50.5.1.8 | Construtores: `new`/`try_new`/`with_allocator`/`try_with_allocator` (+`with_capacity`) | §5.1 | OK | `UniquePtr`, `Rc`, `Arc`, `Array` (sem `with_capacity`/`try_with_capacity`!), `String`, `Map`, `Set` | **`Array<T>.with_capacity`/`try_with_capacity` ausentes** (§5.5/§9.1 `Array<i32>.try_with_capacity(n)`, `Array<u8>.with_capacity(N)` em §6.3.1) — `rg 'with_capacity' ALLOC_ARRAY` vazio; ver G-D2 |
| P50.5.2.1 | `UniquePtr<T>`: `new/try_new/with_allocator/try_with_allocator`, `allocator(read self)`, Deref/DerefWrite/AsPtr, drop 1x | §5.2 | PARTIAL | `ALLOC_UNIQUE`; `phase50_unique_ptr_*_differential`; `alloc_unique_ptr.tn` (constrói por literal) | **`UniquePtr<T>.allocator()` ausente** (só Rc/Weak/Arc/ArcWeak têm `allocator`; `rg 'function allocator' ` l.1223–1537) |
| P50.5.2.2 | `deref_write` devolve `write T` (vista, não cópia) | §4.3/§5.2 | UNVERIFIED | `ALLOC_UNIQUE`: `deref_write` = `self.ptr.raw_read()`; banner admite "returned value is still a non-owning copy" | semântica de escrita via `deref_write` não testada em `.tn` (alloc_unique_ptr.tn só imprime) |
| P50.5.2.3 | Owners não `Copyable`; cópia implícita é erro | §5.2–5.4, §9.2 | OK | sonda d1 (`let b = a; a.strong_count()` → E0801); `rc_weak_*` | mensagem cita `%0` (temp MIR), span na declaração — diag fraco |
| P50.5.2.4 | `UniquePtr<T>` transferível iff `T` | §5.2/§5.4 | OK | **corrigido 2026-10-17 (A50-owning-storage-02):** `@thread_follows` (fase 47 rev 59) e `UniquePtr` anotado — cada propriedade segue a **correspondente** do argumento de tipo (regra dos todos-os-argumentos). Evidência: `tests/parallel/spawn_unique_ptr_thread_bound_capture.tn` (`UniquePtr<@thread_bound>` → **E4702**) e `tests/parallel/unique_ptr_thread_properties.tn` (`UniquePtr<i32>` = ambos, `UniquePtr<@thread_bound>` = nenhum, `UniquePtr<HoldsPtr>` = transferível-não-compartilhável) | antes a derivação estrutural lia `NonNull` cru e descartava `T` (nos dois sentidos) |
| P50.5.3.1 | `Rc`: `new/try_new/with_allocator/try_with_allocator/clone/strong_count/weak_count/is_unique/get_mut/downgrade/allocator`; `Weak` idem + `upgrade` | §5.3 | OK | `ALLOC_RC` l.1192–1396; `rc_weak_upgrade.tn`, `core_rc_arc_get_mut.tn`; `rc_weak_counts_and_upgrade` | |
| P50.5.3.2 | `get_mut` = `some` iff `strong==1 && weak==0` | §5.3/§5.9 | OK | `core_rc_arc_get_mut.tn`; `rc_arc_get_mut_view_differential` | |
| P50.5.3.3 | Sem `DerefWrite` em `Rc`/`Arc` | §5.3 | OK | `Rc<T> implements RcAccess, Drop, Deref, AsPtr` | sem teste negativo |
| P50.5.3.4 | `Weak.upgrade` → `none` com `strong==0`; drop de T 1x; bloco liberado ao último weak | §5.3/§5.9 | OK | `rc_weak_drops_value_before_block`, `rc_weak_releases_origin_block` | |
| P50.5.3.5 | `Rc`/`Weak` nunca transferíveis/compartilháveis; uso entre workers → **E4702/E4703** | §5.3, §9.2, §9.5#18 | **MISSING (aceita)** | sondas th1/th2/th3: `Rc` capturado em `parallel { spawn { … } }` e em `parallel for` (que corre em threads reais, `tn_parallel_for`) → **sem diagnóstico**; `@thread_bound` struct capturada em `spawn` também aceita; `rg 'E4702\|E4703' crates` vazio | só a *propriedade* é computada (`.ThreadTransferable` meta, `arc_thread_properties.tn` imprime `false`), nunca aplicada. Rc.clone concorrente em `parallel for` = corrida em contador não atômico |
| P50.5.4.1 | `Arc/ArcWeak` com `Atomic<usize>`; `ThreadSafeAllocator` obrigatório | §5.4 | OK | `ALLOC_ARC` (`tn_atomic_usize_*`); sonda d2: allocator não-TS rejeitado (E0301) | contagens via `extern(native)` runtime; `Atomic<usize>` do §5.4 não é usado (usa `tn_atomic_usize_*` sobre `Ptr<usize>`) |
| P50.5.4.2 | `ThreadTransferable/Shareable(Arc<T>)` iff `T` ambos; `@thread_safe` | §5.4, P50-07-R3 | OK (propriedade) | `tests/parallel/arc_thread_properties.tn`, `arc_thread_properties_differential` | aplicação ausente (ver P50.5.3.5) |
| P50.5.4.3 | E4714 para alvo sem atômicos p/ `Arc` | §5.4/§2.6 | UNTESTED | `core.atomic` externos; E4909 em alvos fora de v1 (`runtime_binding_unsupported_target.tn`) | E4714 é para `Atomic<T>` do usuário; `Arc` não passa por ele |
| P50.5.5.1 | `Array<T>`: `len/capacity/is_empty/push/pop/reserve/resize/clear/get/slice/iter` + `try_*` | §5.5 | OK | `ALLOC_ARRAY` `ArrayAccess<T>`; sonda d3; `core_array*.tn`, `phase50_owning_array_differential` | |
| P50.5.5.2 | Crescimento = allocate + relocate + deallocate (nunca byte copy de não-TriviallyRelocatable) | §5.5 | OK | `core_array.tn` (4→8 sem drop, cada elemento 1x); `core_array_resize_*` | |
| P50.5.5.3 | `resize` só para `T.Copyable`; não-Copyable rejeitado | §5.5 | OK | `core_array_resize_noncopy.tn`, `core_array_resize_generic_noncopy.tn` | |
| P50.5.5.4 | `Array<T,N>` fixo é não-alocante; migração P54-11/C3 | §5.5 | UNVERIFIED | `tests/arrays/*` (Phase 54); não auditado aqui | ver relatório Phase 54 |
| P50.5.5.5 | **Invariantes internos do `Array` protegidos** (superfície pública sem operação crua, §4.2/§5.1) | §4.2, §5.1, §8.1#15 | **DEVIATES (aceita, memory-unsafe)** | sonda s4: `a.length = 1000000;` (fora de `trusted`) → `tn check` ok; `tn run` → processo termina com status ≠ 0 (leitura fora do bloco) | todos os campos de `Array`, `String`, `Rc`, `StringSlice`, `Layout`, `AllocatorHandle` são `export struct` com campos acessíveis; ver G-D3 |
| P50.5.6.1 | `StringSlice.from_utf8` valida (overlong/surrogate/>10FFFF/incompleto) → `Utf8Error` | §5.6 | OK | sonda d3 (`FF FE`, `C0 80`, `ED A0 80` → Err); `alloc_string_slice.tn`, `alloc_string_slice_on_both_backends` | `Utf8Error` = `InvalidUtf8(usize)` |
| P50.5.6.2 | "Bytes inválidos nunca viram StringSlice válido sem validar/`trusted`" | §5.6, §9.5#4/#13 | **DEVIATES (aceita)** | sonda s1: `alloc.string.StringSlice(bad_bytes, 2)` (literal, fora de `trusted`) → aceito; `.len()` = 2 | invariante quebrável por qualquer código seguro |
| P50.5.6.3 | `StringView` desconhecido | §5.6 | OK | sonda a3 (área A) | |
| P50.5.6.4 | `String.new/try_new/with_allocator/try_with_allocator`; cresce via `reallocate` | §5.6 | OK | `ALLOC_STRING` l.2039; `phase50_owning_string_differential` | |
| P50.5.6.5 | `String`/`StringSlice` equals/hash por bytes | §3.5 | OK | `core_string_hashable.tn`, `string_hashable_differential` | |
| P50.5.6.6 | Literal de string não é `StringSlice`: criar `String` exige bytes+`from_utf8` | §5.6 | UNTESTED/gap | sonda d3 primeira versão: `s.push_str("héllo")` → E0301 (`string` vs `StringSlice`) | spec não diz como o literal vira `StringSlice`; ergonomia/lacuna |
| P50.5.7.1 | Drop exatamente uma vez; elementos de Array/range em ordem reversa (rev 79) | §5.7 | OK | `core_array.tn` ("54321"); `alloc_unique_ptr.tn`; `owning_array_drops_elements_at_scope_end` | |
| P50.5.7.2 | Construção multi-elemento falha: dropar construídos, desalocar, `Err` | §5.7/§5.9 | UNTESTED | só há allocators Bump que sempre falham em `alloc_unique_ptr.tn`/`alloc_allocator_surface.tn`; nenhum teste de falha no meio de uma construção de vários elementos (`Map`/`Array` com allocator que falha na 2ª chamada) | |
| P50.5.7.3 | OOM infalível = abort | §5.7 | UNTESTED | `abort_fatal` existe; `tn_default_abort` | nenhum teste executa o caminho de abort (não é possível com o `DefaultAllocator`) |
| P50.5.8.1 | `Map<K: Hashable,V>`: `new/with_capacity/len/is_empty/contains_key/get/insert/remove/clear/iter/keys/values` | §5.8 | OK | `ALLOC_COLLECTIONS` l.2382+; sonda d3; `collections_map_differential`, `core_collections_map.tn` | `insert` devolve `void` (substitui silenciosamente, §5.8 não fixa) |
| P50.5.8.2 | `Set<T: Hashable>` idem | §5.8 | OK | `core_collections_set.tn`, `collections_set_differential` | |
| P50.5.8.3 | `K` não-`Hashable` rejeitado por bound | §5.8/§9.2 | OK | `tests/layers/core_collections_key_bound.tn` | |
| P50.5.8.4 | `Deque` etc. nomes desconhecidos | §5.8/§9.5#12 | OK | `alloc_deferred_collection.tn`, `alloc_v1_collection_names.tn`; sonda a4 | só `Deque` testado; `BTreeMap`/`LinkedList`/`BinaryHeap`/`StringBuilder`/`ByteBuffer` não |
| P50.5.8.5 | Iteração determinística | §5.8 | OK (v1) | armazenamento contíguo em inserção; **busca linear** O(n) por chave | `perf`: `find` varre o bloco (`ALLOC_COLLECTIONS` `find`), hash só filtra; Map de n entradas = O(n²) |
| P50.5.9.1 | Tabelas §5.9 de procedência/falha/alias/ciclo de vida | §5.9 | PARTIAL | alias/ciclo: coberto (Rc/Arc differentials); procedência com capacidade ≠: coberta por construção (owner só usa a armazenada) mas `UniquePtr.new` e a região (P50.5.1.7) a quebram; double-free manual: sem diag (E3702 inexistente) | |
| P50.5.9.2 | Zero-size: `allocate` devolve ponteiro não-nulo; dealloc no-op | §5.1#5 | UNTESTED | capacidade-0 Array "0→4→dobra" (`core_array.tn` print capacity) cobre parcialmente | |

## 2. Diagnósticos

| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E4702/E4703 | §5.3/§5.4/§7/§9.2 | **nunca** | nenhum (só propriedade em `arc_thread_properties.tn`) | MISSING |
| E4714 | §5.4 | `ty/check.rs:7352` (só `Atomic<T>`) | `tests/parallel/atomic_unsupported.tn` | PARTIAL p/ Arc |
| E3702 | §5.7/§5.9 | nunca | nenhum | MISSING |
| E4001/E4002 | §5.1#3 | Phase 40 | `trusted/*requires_trusted.tn` | OK p/ cru; mismatch de allocator não é diagnosticável |
| E3701 | (não citado) | `check.rs:11020,12383` (move_range não movível) | `core_array_resize_noncopy`? (E3701 não afirmado) | órfão na spec |
| E2101 | (região, Phase 16) | `check.rs` | `tests/regions/region_escape.tn` | não cobre owners da stdlib (G-D1) |

## 3. Banner (I4)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "every owning type … refuses a language copy" (P50-07-R4, rev 33/34) | verdadeira | d1 + `Drop` ⇒ não Copyable |
| "the public owning surface exposes no raw operation" (§4.2, §8.1#15) | **falsa** | s1, s2, s4: campos públicos |
| "`UniquePtr<T>.try_with_allocator` … P50-I4-R3 closed" | verdadeira | `phase50_unique_ptr_try_with_allocator_differential` |
| "Array: `Array<T>` surface incl. `with_capacity`" (§5.5 e §9.1) | **falsa/ausente** | `with_capacity` não existe em `ALLOC_ARRAY` |
| "I4-J … §5.7 lifecycle asserted by `tests/layers/core_array.tn`" | verdadeira | arquivo |
| "the thread-property assertion mechanism landed (P50-07-R3)" | verdadeira para derivação; **sem enforcement** | th1–th3 |
| "P50-07-R5 capability lifetime tracking deferred" | consistente | `UniquePtr.new` armazena endereço de local |

## 4. Design ↔ spec
Ver relatório de design. Lacuna notável: o design (§§14–27) exige `Box<T>`-substituto com "no raw operations", e §21 `Copyable=false` — ambos adotados na spec, mas o encapsulamento de campos não é expresso como regra verificável (nenhum `private`/visibilidade de campo em §5).

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| Modelo de dados | 2 | structs com campos concretos (embora campos `alloc: Allocator` vs `AllocatorHandle` divergem — nota na própria spec) |
| Algoritmo | 1 | crescimento 0→4→dobra, `find` linear só no banner, não normativo |
| Exemplo trabalhado | 1 | tabelas §5.9 são o melhor; sem fonte→MIR |
| Tabela de erros | 1 | §5.9 usa E3702 (inexistente) e "trusted contract violation" sem código |
| Interfaces entre estágios | 0 | interação alocação ↔ `region` (Phase 16) ↔ GC não definida |
| Critérios de aceite | 2 | |

## 6. Gaps

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| G-D1 `tn_default_alloc` dentro de `region{}` aloca no arena da região; owners (`UniquePtr`/`Array`/`String`/`Rc`) movidos para fora ficam dangling (sonda g1: valor lixo) | impl-defect | P50.5.1.7 | **alta** | runtime-c `tn_alloc_checked_desc` + Phase 16/50 |
| G-D2 Rc/Arc/UniquePtr em `parallel for`/`spawn` aceitos; E4702/E4703 nunca emitidos | impl-defect | P50.5.2.4, P50.5.3.5 | **alta** | ty (Phase 47) |
| G-D3 campos de `Array`/`String`/`StringSlice`/`Rc`/`Layout` públicos e mutáveis fora de `trusted`: `a.length = N` → leitura fora do bloco; `StringSlice(bad, 2)` constrói string inválida; `Layout(0,3)` ignora `Layout.new` | impl-defect + spec-defect (sem regra de encapsulamento) | P50.5.5.5, P50.5.6.2, P50.5.1.1 | **alta** | resolve/ty (visibilidade de campo) + stdlib |
| G-D4 `Array<T>.with_capacity`/`try_with_capacity` ausentes, prometidos em §5.5/§9.1/§6.3.1 | impl-defect | P50.5.1.8 | média | stdlib `ALLOC_ARRAY` |
| G-D5 `UniquePtr<T>.allocator()` ausente (§5.2) | impl-defect | P50.5.2.1 | baixa | stdlib |
| G-D6 `DefaultAllocator.dealloc` é no-op, ramo de região não checa NULL; §5.9/§5.7 não testadas em OOM real | impl-defect/test-missing | P50.5.1.5, 5.7.2/3 | média | runtime |
| G-D7 `Map`/`Set` com busca linear (O(n²)) | perf | P50.5.8.5 | baixa | stdlib |
| G-D8 Falha no meio da construcao de multiplos elementos sem teste | test-missing | P50.5.7.2 | média | 2026-11-01 |
| G-D9 `UniquePtr.new` guarda o endereço de um local; `deref_write` retorna cópia (não vista) | impl-defect (reconhecido) | P50.5.2.2 | média | stdlib/Phase 41 — a cópia devolvida por uma view não pode mais virar dono: a dupla destruição que ela permitia é o **A41-08** (fechado 2026-11-18, E2510); a metade de escrita (`deref_write` sem vista real) continua BLK-3, diagnosticada por E4110 |
| G-D10 Diagnóstico de uso após move cita `%0` | impl-defect (diag) | P50.5.2.3 | baixa | mir/ownership |
| G-D11 `Set<T>` / `Map<K, V>` instanciados com um `T`/`K` que nao implementa `Hashable` (por exemplo `Set<i32?>` ou uma struct sem o contrato) nao dao um erro de contrato violado: dao dois `E9002` "unresolved bound method call" dentro de `<stdlib:alloc.collections>`, sem span do usuario. O contrato `T: Hashable` de §5.8 deveria ser um erro no ponto de uso (E2406, o codigo de contrato nao satisfeito da fase 24 rev 17; o E2201 que esta linha citava antes e o da fase 22). Probe `probes/A50-owning-storage-11.tn` | impl-defect (diag) | P50.5.8.1 | média | ty/stdlib |
| G-D12 Uma chamada de método por *bound* genérico (`P: ops.Deref<Pt>`, `p.deref()`) sobre um implementador **genérico** da biblioteca (`UniquePtr<Pt>`) não instancia o método: o LLVM chama `@tn_fNNN`, que nunca foi gerado (E0803 do clang, "use of undefined value"). Medido em árvore limpa com `Deref` (anterior à fatia BLK-3 1); um implementador concreto (`Cell`) funciona, e `tests/layers/place_dynamic_bound.tn` fixa só esse caso. Probe `probes/A50-owning-storage-12.tn` | impl-defect | P50.5.2.2 | média | mir/codegen (instância do método de `implements` genérico via `Callee::Bound`) |
| G-D13 Um método **herdado** chamado por um valor de interface de uma interface genérica mantém o parâmetro da super-interface: `d.deref()` com `d: ops.DerefWrite<i32>` tem tipo `T` em vez de `i32` (E0301). O método próprio da interface genérica é substituído. Probe `probes/A50-owning-storage-13.tn` | impl-defect | P50.5.2.2 | média | ty (substituição dos argumentos de super-interface em chamada dinâmica) |
| G-D14 Um lugar capturado por um closure que **escapa** perde a escrita (copia) - **verificado: é a regra do Phase 17, igual a um alias `write`**; payload com estado é E2510. Fechado por verificação, fixtures `tests/layers/place_closure_capture.tn` e `tests/typecheck/place_closure_escape_owned_e2510.tn` | impl-defect | P41.3.8 | média | ty/hir (captura de local de lugar) |
| G-D15 O E2510 de um closure que escapa e captura um binding emprestado era ancorado em 1:1 (`dummy_span()` na captura); corrigido: `CaptureUse::span` ancora no literal do closure. Fixture `tests/typecheck/place_closure_escape_owned_e2510.tn` (marcador de linha) | impl-defect (diag) | P17.5.2f | baixa | analyses/mir (diagnóstico de captura) |
| G-D16 Uma função `-> write T` com receptor `read self` (`trusted function velocity(read self): write Vel`) é aceita, e um chamador que só tem `read row: Row` escreve através do lugar devolvido. O lugar devolvido por `-> write T` deveria exigir `write` no que empresta (a loan registrada é `Write`). Probe `probes/A50-owning-storage-16.tn` | impl-defect | P41.3.8 | média | ty (declaração de retorno de lugar) |

## 7. Dados v2
- Status → `docs/status/phase-50.md`: parágrafos "**Implementation (rev 21/22/28/17)**" de §5.1/5.2/5.5/5.6, o bloco "Recorded ownership divergence around views (rev 67)" e "Compiler follow-up (2026-09-28)" de §5.5; "**Implementation (2026-09-29)**" de §5.8.
- Mapa de código: allocator `stdlib.rs:ALLOC_ALLOCATOR` + `runtime-c tn_default_*`; drop/relocate: `T.drop_range`/`T.move_range` (compiler intrinsics, `ty/check.rs:11020`); thread: `ty/meta.rs` (`IsThreadTransferable`) apenas consulta.
- Criar: (a) verificação de captura de worker (E4702/E4703) em `spawn`/`parallel for`; (b) política de alocação "owners escapam da região" (ou bloquear `tn_default_alloc` em região); (c) visibilidade de campo (`internal`/privado) para tipos da stdlib; (d) `Array.with_capacity`.
- Incógnita (spike): como `region` e `alloc.*` devem se compor (arena vs. capacidade explícita).
- Não auditado: lowering MIR/LLVM de `move_range`/`drop_range`, ordem de drop em `Map`/`Set`, `tests/arrays` (Phase 54), `Rc` weak overflow de contador (`strong` `usize` saturação).
