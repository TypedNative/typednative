# Auditoria de design — `docs/design/typednative_phase_50_core_standard_library.md` (Revision 5, 2065 linhas)

Destinos: `adotada→<regra>` | `superada por` | `não adotada` | `aberta`. Spec: `phase-50-core-standard-library.md` rev 79. Plan: `phase-50-core-standard-library-plan.md` (104 linhas). Sondas de código: ver relatórios de área (`phase-50-*.md`).

## 1. Destino por seção do design

| Design § | Tema | Destino | Observação / conflito |
|---|---|---|---|
| 1 Objective | mecanismo no compilador, política na biblioteca | adotada→ spec §0, §8.1#3 | `Result` e `Range`/`Ptr`/`size_of` seguem como builtins por nome (áreas A/B/C): princípio violado na prática, registrado como P50-10 |
| 2.1 `core` | membros de `core` | adotada→ P50.2.1.x | `core.cancellation` (Phase 47) existe no código e não está no design/§2.1 da spec |
| 2.2 `alloc` | membros de `alloc` | adotada→ P50.2.1.x | ok |
| 2.3 `std` | `fs/env/process/time/sync/thread/net` | adotada→ spec §2.1/§6.4 | código tem também `std.io` e `std.context` (fora do design; `std.io.IoError` colide, área E G-E2) |
| 3 Dependency invariant | `core→alloc→std` | adotada→ P50.2.2.1 (E5001) | ok |
| 4 Compiler vs library | | adotada→ §8.1#3 | `Result` por nome, `Atomic` ops compiler-known (`prelude.rs:ATOMIC_TYPE`) |
| 5 Prelude | conjunto pequeno | adotada→ P50.2.5.1 | `Range`/`Ptr`/`NonNull`/`Slice`/`size_of` visíveis sem import (P50.2.5.3) |
| 6 `Result` | enum de biblioteca | adotada→ P50.3.1.1 como DEVIATES (builtin) | spec/design afirmam "library enum"; código `result_def` builtin |
| 7 Comparação / hash | `Equatable`/`Comparable`/`Hashable`/`Hasher`/`DefaultHasher`, sem overloading | adotada→ P50.3.2.x/3.5.x | **conflito spec↔código**: `==`/`<` em struct aceitos e quebram no backend (G-B1); `Array<T,N>`/`Slice<T>` implementers ausentes |
| 8 Range family | | adotada→ P50.3.3.x | bootstrap por `TyKind`; `start..` no MAX exclui MAX (G-B3) |
| 9 Iterator | `next(write self) -> T?` + pack | adotada→ P50.3.4.x | P50-06-R5 aberto (Phase 24 `IterProtocol`) |
| 10 `core.mem` | `size_of/align_of/swap/replace` + helpers de ciclo de vida | adotada→ P50.4.1.x | `forget`/`raw_move` inexistentes; `size_of` global |
| 11 `core.ptr` | `Ptr`/`NonNull` | adotada→ P50.4.2.x | placeholder de módulo |
| 12 Smart ≠ `Ptr` | | adotada→ P50.4.5.x (E5006) | ok |
| 13 Deref protocols | `Deref<T>`... | adotada→ P50.4.3.x | associated type = P50-06-R1 aberta |
| 14 `UniquePtr<T>` | | adotada→ P50.5.2.x | `allocator()` ausente |
| 15 `Rc<T>` / 16 `Weak<T>` | | adotada→ P50.5.3.x | ok |
| 17 `Arc<T>` | | adotada→ P50.5.4.x | |
| 18 Atomics | `core.atomic` | adotada→ P50.2.6.x | `Atomic<T>` do design vs `tn_atomic_usize_*` na stdlib (`Arc` não usa `Atomic<usize>`) |
| 19 Thread properties de `Arc` | | adotada→ P50.5.4.2 | **sem enforcement** (E4702/E4703 nunca emitidos) |
| 20 Smart pointers como bibliotecas comuns | sem hardcode por nome | adotada→ §8.1#3 | `Drop` reconhecido por módulo (ok); thread-safety por `@thread_safe` (ok) |
| 21 Copy de `Rc`/`Arc` | não `Copyable`; `clone` explícito | adotada→ P50.5.2.3 | ok |
| 22 Allocation layer | `Allocator`/`Layout`/`AllocError` | adotada→ P50.5.1.x | `Layout` com campos públicos; default aloca em arena de região (G-D1) |
| 23 Allocator identity | capacidade armazenada | adotada→ P50.5.1.6/7 | violado pela região |
| 24 `Array<T>` etc. | | adotada→ P50.5.5.x | `with_capacity` ausente (G-D4); design lista só `new`... ; migração do literal (C3) fora |
| 25 `Slice<T>` | `len, is_empty, first, last, get, subslice, contains, starts_with, ends_with, iter` | **não coberta pela spec**; código só tem `len()` e `tail()` (sonda `sl.tn`: `is_empty/first/get/contains` → E0302/E0304) | lacuna de spec (§5.5 não lista API de `Slice`) e de implementação |
| 26 `String` | | adotada→ P50.5.6.x | literal→`StringSlice` não especificado |
| 27 Collections | `Map`/`Set` | adotada→ P50.5.8.x | busca linear |
| 28 Errors & panic | | adotada→ §6.1 | `panic` sem forma-fonte (P50-08-R4 aberta) |
| 29 No hidden init | | adotada→ §2.4 (E5003) | E5003 sem critério (G-A2) |
| 30 No mandatory libc | | adotada→ §2.3 | `DefaultAllocator` sobre coletor do runtime (não libc *requerido* pelo usuário, mas o runtime-c usa `malloc`) |
| 31 No `no_std` | | adotada→ §1.4 | ok |
| 32 Módulos | árvore proposta | adotada→ §2.1 | `core.metadata` renomeado de `core.meta` (nota no design); `std.io`/`std.context`/`core.cancellation` extras |
| 33 Cross-phase | tabela por fase | adotada→ §10.1 | bem espelhada; Phase 47 "fixed-array numbering" nota ok |
| 34 Required tests | lista de categorias | adotada→ §9.4 | muitas categorias só têm diferencial Rust (não `.tn`) — ver §5 |
| 35 Freeze candidates (38 itens) | | adotada→ §8.1/§8.2 | itens 8, 21, 30 divergem na prática (A/B/D) |
| 36 Open decisions | todas resolvidas | adotada→ §8.4 | consistente: "Still open: none" |
| 37 Final design position | | adotada | |
| 38 io/encoding | P50-09 | adotada→ §6.3 | `read`/`write` → `read_bytes`/`write_bytes` e vectored sem default: divergência não refletida no design (§38.2) |

## 2. Afirmações do design sem cobertura na spec (lacunas de spec)
1. Design §25: API de `Slice<T>` (`is_empty`, `first`, `last`, `get`, `subslice`, `contains`, `starts_with`, `ends_with`, `iter`) e "métodos fundamentais não requerem pacote de extensão". Spec §5.5 só situa `Slice<T>` em `core`; nada normativo sobre a superfície.
2. Design §10: `forget`, `raw_copy`, `raw_move`, "uninitialized access" — spec §4.1 cita como "must integrate", mas não os declara; o código não os tem como `core.mem`.
3. Design §26 conversão `String → StringSlice` implícita/literal: spec não define como um literal vira `StringSlice`.
4. Design §22 "freestanding/arena support" e §30 "no libc requirement": a spec não define o critério E5002 para `extern(native)` (ver área A G-A1).
5. Encapsulamento (invariantes de `StringSlice`, `Array`, `Layout`): design §14/§26 supõem superfície sem operação crua; nem design nem spec dão regra de visibilidade de campos.

## 3. Afirmações da spec que contradizem o design / entre si
| Item | Spec | Design/outra parte | Nota |
|---|---|---|---|
| `start..` no máximo | §3.3 "termina no máximo… none" vs §9.5#10 "yields `T::MAX` then `none`" | Design §8 | conflito interno; código = exclui MAX |
| `Result` | §3.1 "library-defined, compiler knows annotation not name" | código | DEVIATES |
| `Hashable` para `Array<T,N>`/`Slice<T>` | §3.5 e §9.4 "v1 implementer set" | banner "remains — roadblock" | spec contraditória com banner; §8.4 não tem linha de resíduo própria |
| `*_vectored` default | §2.5, §6.3.1, §6.3.2 | código: obrigatórios | sem emenda (Design §38.2 idem) |
| Status | banner "Done (with recorded deferrals)" | §10.2 I1/I2/I4/I5 "Partial" | inconsistência de rastreio |
| Plan "Status: PARTIALLY READY" | Plan l.3 | Plan §8 "READY" | plan-defect; tabela §8 ainda "PARTIAL: P50-06" para 50-R3 |
| Parágrafo "I1-skeleton reconciliation" | §10.2 | §8.4 P50-08-R8 "Landed" | STALE |

## 4. Decisões OPEN/DEFERRED
- Nenhuma OPEN (§8.4). Resíduos com código que já assume resposta: P50-06-R1 (`Deref<T>` por parâmetro genérico — assumido em `CORE_OPS`), P50-06-R5 (código adota `Iterator<T>`), P50-09-R1 (código adota `Reader<E>`), P50-07-R5 (código guarda endereço de local em `UniquePtr.new`; contrato "outlive" não verificado).
- DEFERRED com diagnóstico da forma não suportada: `Deque`/`Cell`/`Display`/`StringView` → E0202 (sondas a3–a6); operador sobre `Equatable` → **sem** diagnóstico (silencioso, G-B1); `panic(...)` → E0201; streaming codec → E0301.
- DEFERRED sem diagnóstico adequado: `Hashable` custom-hasher `Map<K,V,H>` (não sondado), iteração de range não-inteira (não sondado).

## 5. Plan (`phase-50-core-standard-library-plan.md`)
| Item | Veredicto |
|---|---|
| Decision Matrix P50-01…P50-10 | consistente com spec §8.2 |
| Linha "Status: PARTIALLY READY… draft feature" vs "**READY.**" no §8 | STALE/contraditória |
| §8 tabela de rastreabilidade "50-R3 PARTIAL: P50-06" | STALE (P50-06 fechado rev 2) |
| §9 "S2 stays non-normative until OPEN decisions close" | STALE (fechadas) |
| §4 "Exact diagnostic wording and codes are not yet a compatibility contract" | STALE (E5001–E5006 alocados) |
