# Auditoria — Phase 41 Generic Storage Utilities

## 0. Cabeçalho
- spec: `docs/plans/phase-41-generic-storage-utilities.md`, Revision 8 (frozen).
- banner (1ª frase): "**Done** (with recorded deferrals, below) — **increment 1**: `TypeSet<T...>` — `TypeSet<A, B, …>()` construction, `len()`, `contains(id)`, `union`, …" (linhas 3–6 do banner duplicadas: "`TypeSet<A, B, …>()` construction, `len()`…" aparece 2×).
- designs: `generic-type-infrastructure-ecs.md` §45–§48, §63, §66; `address-pinning-relocation.md` (relocação/stable storage).
- código: `crates/ty/src/check.rs` (TypeSet métodos :11780-11858, `canonical_type_set`; RawColumn `allocate` :10958 E4103; `move_range/relocate_range/drop_range` :10984 E4101/E3701; get/set/push :11860-11950 E4102/E4002), `crates/hir/src/lower.rs:3654-3668` (drop_range / move_range lowering), `hir/data.rs:660,672`, `mir/data.rs:505,515`, `codegen-c/body.rs:2071`, `codegen-llvm/items.rs:147-192 tn_move_range_<T>`, `TyKind::{TypeSet,RawColumn}`.
- testes: `tests/storage/*` (33 arquivos; `type_set*`, `raw_column*`, `column_*`, `range_helpers`, `allocate_bad`, `relocate_range_non_movable`, `column_index_bad`, mais e1501_* fora de escopo), `tests/drop/drop_range_reverse.tn`, `tests/typepack/relocation.tn`, `enum_relocation*.tn`, `move_range_non_movable.tn`; Rust `driver/tests/codegen.rs:6469,6481,6520` (move_range element-aware).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P41.2.1 | `TypeSet<T...>` construção, `len`, `contains` | §2, §4 | DEVIATES | check.rs:11780: `contains(id)` recebe `TypeId` (i64 via `expect_coerce`), não `contains<U>()`; `type_set.tn`; probe `s.contains(5)` aceito (false) | spec §4 `contains<U>()`; `TypeId` é `i64` nu — qualquer inteiro aceito (sem tipo forte, ao contrário de `distinct`, Phase 39) |
| P41.2.2 | union/intersection/difference/is_subset_of/intersects | §2 | OK | check.rs:11815-11858; `type_set.tn` + `.expected` | resultado canonicalizado e deduplicado (probe `TypeSet<A,A,i32>().len()` = 2) |
| P41.2.3 | operando não-TypeSet = E4104 | §7 | OK | check.rs:11805,11831; `type_set_bad.tn` | |
| P41.2.4 | `TypeSet` como biblioteca TypedNative | §1, §11.1 | DEVIATES | `TyKind::TypeSet` builtin; banner/§11.5 registram | deferral S1 (módulos) — módulos existem (Phase 43), dependência possivelmente satisfeita: STALE |
| P41.2.5 | representação runtime (bitset vs lista) | §3/§12 | OPEN→assumida | heap slice de TypeIds (§11.7) | §12 ainda "aberta" mas §11.7 fixou |
| P41.3.1 | `RawColumn<T>` `{data,len,cap}` | §3 | DEVIATES | ABI `{ptr,len}` (§11.8); capacity==len | decisão documentada |
| P41.3.2 | `allocate<T>(count)` typed | §2, §4 | OK | check.rs:10958; `raw_column.tn`; probe `P.allocate(-1)` → E0314 literal out of u64 | forma `T.allocate(n)` (não `allocate<T>`) — STALE interface |
| P41.3.3 | E4103 "layout mismatch" | §7 | DEVIATES | check.rs:10971 emitido só p/ tipo Error/Never/Unknown, texto "no representable layout"; `allocate_bad.tn` | spec: "layout mismatch" ≠ "no layout" |
| P41.3.4 | `get(i)` bounds-checked; `set` | §4, §11.9 | OK | check.rs:11922-11950; `raw_column.tn`; probe `col.set(5,…)` → abort "index out of bounds" | |
| P41.3.5 | `get(i) -> read T` / `get_mut -> write T` | §4 | DEFERRED | `get_mut` → E0302+E0304 (probe c41c); `set_unchecked` idem | diagnóstico existe (OK p/ deferral); duas mensagens genéricas ("field access on non-struct") para chamar método ausente |
| P41.3.6 | `get(i)` retorna cópia; sem posse | §6.3 | OK (rev 12) | probe c41a: `get(0)` 2× de tipo com `drop`: nenhum drop dos locais; rev 12 (A41-08): a view não pode ser copiada para um destino com dono — `tests/typecheck/view_return_owned_e2510.tn`, `view_stored_e2510.tn` (E2510) e `tests/layers/view_binding_does_not_own.tn` (`1 1 1 | d1 `, um drop) | o leak do `RawColumn` em si é o G41-1 (o buffer não é liberado); a metade de posse da view está fechada |
| P41.3.7 | (rev 12) uma view não é copiada para um dono: `E2510` em um lugar, um `return` com dono ou um parâmetro `move`, com a view composta (construtor/tupla/array/`Result`) contando | §4.1 | OK | `ty/check/mod.rs` (`expr_contains_view`, `reject_view_into_owner`), `check/expr.rs` (store), `check/stmt.rs` (`return`, binding), `check/mod.rs` (`check_arg_coerced`); fixtures E2510 + run-pass acima; controle negativo: com a guarda desligada as duas fixtures compilam e o probe imprime `7 | drop 7 drop 7` | `Slice<T>` isento |
| P41.3.7 | `push` funcional O(n), capacity == len | §11.11 | OK | `column_push.tn`/`.expected` | |
| P41.3.8 | E4102 índice constante negativo | §7, §11.9 | PARTIAL | check.rs:11922,11944; `column_index_bad.tn` | só negativo; sem E4102 em `set`/`get` fora de range constante conhecido (comprimento não é constante) |
| P41.4.1 | `relocate_range`: bulk se TR / per-elemento se Movable / rejeita se não | §3, §4 | OK | hir/lower.rs:3668; codegen-c body.rs:2071, codegen-llvm items.rs:192 `tn_move_range_<T>`; codegen.rs:6481/6487 (move_fn por elemento); `range_helpers.tn` | §11.10 (rev 3 "bulk memmove para ambos; per-elemento com Phase 28") STALE: glue por elemento existe (Phase 37 inc.3) |
| P41.4.2 | E4101 relocate_range de NonMovable | §7 | OK | check.rs:11011; `relocate_range_non_movable.tn` | |
| P41.4.3 | `move_range` de não-movable | §4 | DEVIATES | check.rs:11020 usa **E3701**, não E4101; `typepack/move_range_non_movable.tn` | spec §7 só fala em relocate_range; código tem dois códigos |
| P41.4.4 | `drop_range(addr, n)` roda drop glue | rev 7 | OK | hir/lower.rs:3654; `tests/drop/drop_range_reverse.tn` | assinatura: `T.drop_range(addr: usize, n)`, spec §4 `drop_range<T>(col, range)` — STALE |
| P41.4.5 | range helpers aceitam só endereços `usize` | §4 | DEVIATES | check.rs:11045 args expect_coerce usize; probe `R.drop_range(col.get_unchecked(0), 2)` → E0301 | não aceitam `RawColumn`/range; precisa `trusted` (E4001) — spec §2 trata como utilitários de biblioteca seguros |
| P41.5.1 | stable storage p/ `@fixed_address`/`@fixed_after_pin` | §2, §5.5 | DEFERRED→Phase 37/40 | banner; E4010/E3701 | sem facilidade da fase 41; coluna de `@fixed_address` (`Fixed.allocate(n)`; `col.push` copia) não sondada: UNVERIFIED se `allocate`/`push` de `@fixed_address` é rejeitado (push copia elementos = relocação) |
| P41.6.1 | sem double-drop/use-after-move | §6.3, §9.3 | UNVERIFIED | `col.set(i, v)` com `v` local: a visibilidade de move em `RawWrite`/`ColumnSet` depende de ownership (ver G40-1); não sondado com tipo `drop` | recomendado probe dedicada |
| P41.7.1 | E0302/E0304 para membros ausentes | §7 | OK | probe c41c | |
| P41.8.1 | run-pass TypeSet/RawColumn/relocate_range; compile-fail E4101 | §8 | OK | `type_set.tn`, `raw_column.tn`, `column_push.tn`, `range_helpers.tn`, `relocate_range_non_movable.tn` | `get_mut` run-pass (§8) impossível: deferral |
| P41.9.4 | "no compiler changes required to use them" | §9.4 | DEVIATES | são builtins do compilador (§11.5) | contradição interna §1/§9 vs §11.5 |

## 2. Diagnósticos
| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E4101 | §7 | check.rs:11011 | `relocate_range_non_movable.tn` | OK |
| E4102 | §7 | check.rs:11922,11944 | `column_index_bad.tn` | PARTIAL |
| E4103 | §7 | check.rs:10971 | `allocate_bad.tn` | DEVIATES (semântica) |
| E4104 | §7 | check.rs:11805,11831 | `type_set_bad.tn` | OK |
| E3701 (órfão de fase) | — | check.rs:11020 | `typepack/move_range_non_movable.tn` | OK (Phase 37) |
| E4002 (reuso) | Phase 40 | check.rs:11875 `get_unchecked` | `column_unchecked_trusted.tn` | OK |

## 3. Banner
| Afirmação | Veredicto |
|---|---|
| TypeSet ops compile-time; ABI heap slice de TypeIds | verdadeira (check.rs canonical_type_set; ver §11.7) |
| `T.allocate(count)` zero-inicializado; E4103; len/capacity; get/set/get_unchecked; E4102/E4002 | verdadeira (zero-init não verificado: UNVERIFIED) |
| `T.drop_range` implementado em ambos backends | verdadeira (hir/lower.rs:3654; codegen.rs / drop_range_reverse.tn) |
| `push` funcional | verdadeira |
| "per-element `move_fn`/`drop_fn` glue — owner Phase 28" | falsa/STALE: per-elemento já existe via Phase 37 (`tn_move_range_<T>`); drop por `drop_range` |
| "TypeSet/RawColumn as library source — owner S1" | STALE/UNVERIFIED: módulos (Phase 43) existem; sem decisão registrada |
| "`get_mut` follow-up, trigger met" | verdadeira (Return-access intent); não implementado |
| banner duplicado (linhas "`TypeSet<A, B, …>()` construction…" 2×) | defeito editorial |

## 4. Design ↔ spec
- Design §46–§48 "library-first" vs implementação builtin: reconhecida (rev 5).
- Spec §2 lista "Stable storage for `@fixed_address`" como in-scope; §11 adia para Phases 37/40 — no escopo mas sem entrega própria; sem teste de `Fixed.allocate`/`push` (UNVERIFIED).
- Abertos §12 (representação TypeSet, allocator traits, growth) — representação decidida (§11.7), growth deferido, allocator traits: Phase 50 (`tests/layers/alloc_*`) já resolve fora desta spec; §12 não atualizado.

## 5. Qualidade da spec
| item | 0-2 | falta |
|---|---|---|
| modelo de dados | 1 | `{data,len,cap}` vs `{ptr,len}` real |
| algoritmo | 1 | dispatch relocate; sem especificação de zero-init/overflow de `allocate`/`push` |
| exemplo trabalhado | 0 | nenhum |
| tabela de erros | 1 | E4103 mal definido; E3701 omitido; E0302/E0304 só prosa |
| interfaces | 1 | formas `<T>` stale (`T.allocate`, `get` retorna cópia) |
| critérios | 1 | §9.4 contradiz §11.5 |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev | Dono |
|---|---|---|---|---|
| G41-1: elementos de `RawColumn` com destrutor nunca são dropados e o buffer nunca é liberado; `push` copia sem mover (vazamento + cópia de `@fixed_address` não sondada) | impl-defect/design-open | P41.3.6/5.1/6.1 | média | ty/codegen (RawColumn drop glue) |
| G41-2: `col.set/push` com valor needs_drop: interacao com move nao coberta por teste (depende de G40-1) | test-missing | P41.6.1 | média | 2026-11-01 |
| G41-3: `TypeId` é `i64` sem tipo (qualquer inteiro em `contains`) | design-open | P41.2.1 | baixa | ty (candidato a `distinct`, Phase 39) |
| G41-4: spec stale: §11.10, §3/§4 interfaces, deferrals Phase 28/S1, E4103, banner duplicado | spec-defect | vários | baixa | docs |
| G41-5: range helpers exigem `trusted`+`usize`; spec promete utilitários seguros sobre `RawColumn` | spec-defect | P41.4.5 | baixa | docs/ty |
| G41-6: E4102 só para negativo constante | impl-defect | P41.3.8 | baixa | ty check.rs:11922 |
| G41-7: mensagens E0302+E0304 duplicadas para `get_mut` | impl-defect | P41.3.5 | baixa | ty |
| G41-8: uma view (`-> read T`/`-> write T`, em qualquer profundidade de composição) copiada para um destino com dono — um lugar (`b.h = view(p)`), um `return` de tipo com dono, um parâmetro `move` — vira um segundo dono: o destino e o dono da view destroem o mesmo conteúdo (medido `drop 7 drop 7` para um `H`); no binding a cópia nunca é dropada e sobrevive ao dono. **CORRIGIDO 2026-11-18** por P41.3.7/E2510 | impl-defect | P41.3.5, P41.3.6 | média | ty `check` (`expr_contains_view`/`reject_view_into_owner`) |
| (**fechado**, A41-09) Uma view devolvida por uma função de biblioteca (`Array.slice()`, `iter()`, `get()`) não era rastreada. Agora `returns_receiver_view` (resultado `Slice<T>`, ou resultado `read`/`write` cujo tipo não é copiável ou não é pointer-free) alimenta uma assinatura **declarada** `(0, acesso do receptor)` em `CallSigs`; o `let` registra o loan (`register_loan`, com o acesso do receptor) e o `view_roots` usa o receptor como raiz mesmo quando ele vem de uma chamada (`Array.with_capacity`). `Array.iter`/`iter_mut` passam a devolver `read ArrayIter<T>`/`read ArrayIterMut<T>` (o cursor emprestado). O confronto sintético de uma sub-slice deixou de colidir com o loan loop-carried no ponto de fronteira; `alloc.io`/`alloc.encoding` criam a view por iteração/chamada (o `append_bytes` continua sobre o `Array`). Fixtures `tests/typecheck/view_library_{slice,slice_move,get,iter,slice_mut,iter_mut}_*`; probe A41-09 `accepts` -> `rejects:E1101`; corpus 2159/0; o ECS builda e roda (`query_position`/`mutate_place` com os checksums de sempre). O move do dono reporta **E1103** no binding (o código de move-during-access), enquanto o resumo da rev 16 diz E1101/E1102: correção de redação pendente. | impl-defect | P41.3.10 | alta | ty `view_roots` / analyses `mir_access` / mir `lower` |
| (**fechado**, A41-10) Uma chamada **dinamica** (`VirtualCall`/`InterfaceCall`) de um slot `read`/`write` era tratada como owned: o resultado da view ganhava obrigacao de drop e era destruido junto com o dono (medido `edd`; double free real sob `--no-gc`). Agora `Rvalue::{VirtualCall,InterfaceCall}` carregam `view`, resolvido por `ty::tables::dynamic_method_def` (interface/super-interface ou vtable da classe); `mir_drops` nao dropa a view, `register_declared_view_loan` registra o loan do receptor e o checker reconhece a chamada dinamica em `view_return_call` (E2510). Fixtures `tests/layers/view_dynamic_deref.tn` e `tests/typecheck/view_dynamic_{owned_e2510,loan_e1101}.tn`; probe A41-10 `prints:edd` -> `prints:ed`. | impl-defect | P41.3.10, P41.4.1 | alta | ty/mir/analyses |
| (**fechado**, A41-11) O predicado do checker para E2510 era mais amplo que o dos drops/loans: qualquer retorno `read`/`write` (exceto `Slice`) contava como view, mesmo um valor copiado (`read i32?` de `Array.get`). Composto em um agregado com dono (`return S { x, h: H(1) }`), o escalar era recusado como "segundo dono" (falso positivo). Agora `ty::meta::returns_alias_view` exclui o valor copiado (`Copyable` e pointer-free) e o caso `Slice` (deferido para 54-B1/M1); `expr_contains_view` usa esse predicado, enquanto `view_return_call` continua sendo a pergunta de declaracao (E4110). Fixture `tests/layers/view_scalar_copy.tn` (+`.expected`); probe A41-11 `rejects:E2510` -> `accepts`. | impl-defect | P41.3.5, P41.3.6 | media | ty check (E2510) |
| (**fechado**, A41-12) `let move t = view(...)` era aceito e o `move` era inerte: a view nao possui nada, entao a marca prometia uma transferencia de posse que nao acontecia (sem double-drop: um unico `drop`, o do dono). Agora `check_let_stmt` recusa `let move` cujo inicializador e uma view aliasante (`expr_contains_view`, o mesmo predicado do E2510) com E2510; a forma `let`/`let read` continua aceita. `Slice` fica fora do predicado aliasante (view por tipo; M1/54-B1). Fixture `tests/typecheck/let_move_view_e2510.tn`; probe A41-12 `accepts` -> `rejects:E2510`. | impl-defect | P41.3.7, P41.4.1 | media | ty check (stmt) |
| (**fechado**, A41-13) **Um agregado retornado que contém uma view de um parâmetro `read` destrói o elemento duas vezes**: `struct Holder { s: [H] }` e `function mk(read a: Array<H>): Holder { return Holder(a.slice()); }` compilam sem diagnóstico e imprimem `1 \| d1 d1` (o `Holder` e o `Array` dropam o mesmo `H`); sob `--no-gc` o executável termina com erro. É a composição de view em dono que o E2510 de P41.3.7 isenta para `Slice`; a raiz é a mesma de A41-09 (o tipo slice é owned e view ao mesmo tempo) e fecha com o split do 54-B1 (`docs/design/phase54-54b1-owned-slice-design.md`) | impl-defect | P41.3.7, P54.2.2 | alta | ty check (`expr_contains_view`, isenção de `Slice`) e mir_drops; probe `probes/A41-13.tn` (`prints:1 \| d1 d1 `); **fechado 2026-11-21 pela regra interina**: `view_call_aliases` conta como view um `Slice<T>` devolvido por **método** (o mesmo critério `returns_receiver_view` dos drops), então compô-lo num agregado com dono é E2510; um `[T]` devolvido por função livre continua dono. O split do 54-B1 continua sendo a solução de tipo (a view deixa de ter drop); esta regra o antecede e fica obsoleta quando ele pousar. Fixtures `tests/typecheck/view_slice_into_aggregate_e2510.tn` e `view_slice_read_in_place.tn` (`22 \| d2 d1 `, o controle: ler, ligar e passar a `read` continuam aceitos) |
| (**fechado**, A41-14) uma view de um parametro `read` de array guardada num agregado e devolvida por valor nao e um loan registrado; o chamador pode mover/reatribuir o dono (o bloco e liberado) e a view devolvida le memoria liberada (sob `--no-gc`, imprime um valor velho). O retorno e um construtor, entao `ReturnAliasMap` nao contribui e `CallSigs` nao tem assinatura. Pre-existente, nao e o root de call-result do 54-B1. Probe `A41-14` (`check`, defect `accepts`). Fechamento independente em main (`c5a87c5b`: `return_view_params` e `call_signatures`) e no ramo I1/I2 (`cb446f02`: `return_loan_params`/`aggregate_loans`), com probe `accepts -> rejects:E1103`. O ramo I1/I2 também cobre campos sobrescritos, wrappers, construtores de closure, união de alvos indiretos e consumidores de retenção; a retenção por coleção mutável A41-15 permanece aberta. | impl-defect | P41.3.10, Phase 54 rev 17 | alta | analyses `view_roots`/`mir_access` (`CallSigs`), ty `check` |
| A41-15: a library `Array<Slice<T>>` returned after `push` of a parameter view does not carry the element loan. The caller can move the source owner before reading the stored view through `get`. Accepted by both the pre-I1/I2 compiler and the new checker; no invalid access executed. This is retention through mutable collection storage, not a direct aggregate constructor return. Probe A41-15 (`check`, defect `accepts`); broader collection-effect propagation remains outside I1/I2. | impl-defect | P41.3.10, P54.2.1.5a | alta | analyses return-loan/view-root summaries and library collection effects |
## 7. Dados v2
- Banner (linhas 3–60) → `docs/status/phase-41.md`; corrigir duplicata nas linhas 8–9.
- Mapa: parser → ty check.rs (TypeSet :11780; RawColumn :11860; allocate :10958; range :10984) → hir lower.rs:3654/3668 (`HirExprKind` MoveRange/DropRange data.rs:660/672) → mir data.rs:505/515 → codegen C body.rs:2071 / LLVM items.rs:192.
- Falta criar: drop glue de `RawColumn`; `get_mut`; tipo para TypeId; range helpers aceitando coluna.
- Exemplo sugerido: `tests/storage/range_helpers.tn` (pin + move_range + sum).
- Incógnitas: política de posse da coluna (quem dropa/free) — requer spike com `ops.Drop` (Phase 50).
- Sem auditar: zero-init real em C/LLVM, `tn_bounds_check` semântica de overflow, tests/storage/e1501_* (fora da fase).
