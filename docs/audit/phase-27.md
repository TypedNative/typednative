# Auditoria — Phase 27 Interface Dynamic Dispatch & Generic Constraints

## 0. Cabeçalho
- spec: `docs/plans/phase-27-interface-dispatch-generics.md`, Revision 7 (frozen). Banner: "Partial — interface values (fat pointers/itables) for struct and class implementers, `InterfaceCall`, object safety, content-based itable dedup, heterogeneous interface-value collections, single-value coercion, class/interface handle storage integration (rev 5…), the rev 6 `for`-body dynamic-dispatch precision fix, and the rev 7 super-interface conformance rule … are implemented; `Heap + Owned`/`Heap + Region` handle selection and deeper struct-`data` escapes remain."
- designs: `docs/design/interfaces-inheritance-dispatch.md`, `docs/design/class-memory-model.md`.
- código verificado: `crates/ty/src/check.rs` (`interface_object_safe` L3099-3145; E2506 L2171; escape E0301 L13900-13910; `implements_interface` L13947/L14026), `crates/ty/src/tables.rs` (`interface_closure` L948, `implements_interface` L970-990), `crates/mir/src/lower.rs` (`coerce` L709-760; `InterfaceCtor` L748/L3003), `crates/mir/src/data.rs` (`Rvalue::InterfaceCall` L756), `crates/codegen-c/src/types.rs:100-250` e `crates/codegen-llvm/src/types.rs:109-290` (itables, E2508), `crates/analyses/src/report.rs:25-60` (E2001/P1900), `crates/analyses/src/mir_access.rs:1159` (rev 6).
- testes: `tests/interfaces/` (`interface_value*`, `heterogeneous*`, `itable_dedup`, `not_object_safe*`, `forbody_dynamic_dispatch`, `object_safe_constraint`, `interface_collection_*`), `tests/classes/handle_storage_traced.tn`, `tests/storage/strict_{class_handle,interface_value}.tn`, `tests/layers/interface_value_*.tn`; Rust: `crates/driver/tests/codegen.rs` (`interface_value_by_ref_differential` L2471, `interface_value_write_local_differential` L2585, `interface_value_generic_arg_differential` L2426, `interface_write_receiver_struct_dispatch` L3673).

## 1. Inventário de regras

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P27.5.1.1 | Valor de interface = fat pointer `{data,itable}` | §5.1/§11.1 | OK | `ty/src/layout.rs:34 Interface => (16,8)`; `tests/interfaces/interface_value.tn(+.expected)` | |
| P27.5.1.2 | `coerce_to_interface` exige `implements` (E0301) | §5.1/§6.2 | OK | `check.rs:13947,14026`; `tests/interfaces/interface_value_non_implementer.tn` | |
| P27.5.1.3 | `value.m()` ⇒ `InterfaceCall{slot}` | §5.1 | OK | `mir/data.rs:756`; `tests/interfaces/forbody_dynamic_dispatch.tn(+.expected)` | `arg_access` adicionado (fase 24 rev 14) |
| P27.5.2.1 | Objeto-inseguro: `move self`, método genérico, `Self` em parâmetro → E2506 | §5.2 | DEVIATES | `check.rs:3099 interface_object_safe`: rejeita também **receptor sem acesso explícito** (`_ => return false`, L3116), parâmetro/retorno de tipo interface (L3118-3131) | Mais estrita que a spec; sem documentação |
| P27.5.2.2 | Interface não-segura permanece usável como bound | §5.2 | OK | `tests/interfaces/object_safe_constraint.tn(+.expected)`, `not_object_safe.tn`, `not_object_safe_generic.tn` | |
| P27.5.3.1 | `<T: I>` estático vs valor interface dinâmico | §5.3/§6.1 | OK | `tests/interfaces/generic_bounds.tn`, `codegen.rs:3416 generic_bounds_static_dispatch` | O teste "(check HIR is a direct call)" do §8 é diferencial de saída, não inspeção de HIR |
| P27.5.4.1 | Handles com obrigação de storage ⇒ `Heap+Traced` com flag de fallback | §5.4 rev 5 | OK | `tests/classes/handle_storage_traced.tn(+.expected)`; `analyses/src/report.rs:25` | |
| P27.5.4.2 | `--strict-memory` ⇒ E2001; modo default ⇒ nota P1900 | §5.4/§7 | OK | `report.rs:39,49`; `tests/storage/strict_class_handle.tn`, `strict_interface_value.tn` | P1900 sem teste `.tn` (nota de perf) — UNTESTED |
| P27.5.4.3 | Handles emprestados `read`/`write` mantêm decisão por frame | §5.4 | UNVERIFIED | sem teste localizado | |
| P27.5.4.4 | `Heap+Owned`/`Heap+Region` p/ handles | §2/§5.4/§12 | DEFERRED | `report.rs`: só Traced; sem diagnóstico necessário (nenhuma forma aceita-mas-não-suportada) | §2 "In scope" lista Owned/Region mas §5.4/§12 adiam: texto inconsistente |
| P27.5.5.1 | Literal de array coage por elemento p/ `[I]`; heterogêneo sem alvo = E0301 | §5.5 | OK | `tests/interfaces/heterogeneous_collection.tn(+.expected)`, `interface_collection_non_implementer.tn` | |
| P27.5.5.2 | Slice de interface armazenada inline como pares | §5.5 | OK | `tests/interfaces/heterogeneous.tn(+.expected)` | |
| P27.5.5.3 | Struct `data` = endereço de temporário; retorno de slice com structs ⇒ E0301 | §5.5/§5.6 | PARTIAL | `check.rs:13900-13910`; `tests/interfaces/interface_collection_struct_return.tn`, `interface_value_struct_return.tn` | Formas "deeper escapes" (agregado que escapa, parâmetro, closure) aceitas **sem diagnóstico** — DEFERRED sem trava; dangling possível — alta |
| P27.5.6.1 | Coerção de valor único em let/assign/return/campos via `FnBuilder::coerce` | §5.6 rev 4 | OK | `mir/src/lower.rs:709-760`; `tests/interfaces/interface_value_single.tn(+.expected)`, `interface_value_write_local.tn(+.expected)` | |
| P27.5.6.2 | Atribuir outro implementer a campo-interface reconstrói o par inteiro | §5.6 | UNTESTED | `lower.rs:coerce` reconstrói por construção; sem teste dedicado nomeado | |
| P27.5.6.3 | `implements` transitivo sobre `extends`; coerção a super-interface; itable por interface do fecho (rev 7) | §5.6 rev 7 | PARTIAL | `tables.rs:948 interface_closure`, `codegen-{c,llvm}/src/types.rs:113/150`; teste indireto `tests/layers/alloc_allocator_surface.tn` | Sem fixture dedicada em `tests/interfaces` |
| P27.5.6.4 | Valor de sub-interface não sofre upcast | §5.6 | UNTESTED | `lower.rs:coerce` (operando interface intocado) | Sem teste negativo |
| P27.5.6.5 | Chamada dinâmica em `for` não reporta E1101 (rev 6) | rev 6 | OK | `mir_access.rs:1159`; `tests/interfaces/forbody_dynamic_dispatch.tn`, `mir_access.rs:1366` | |
| P27.6.4 | Interface value gerenciada mantém `data` alcançável (GC) | §6.4/§9.4 | PARTIAL | `tests/interfaces/heterogeneous_collection` com `TN_GC_THRESHOLD` (spec §8); localizado só `codegen.rs` teste de `heterogeneous` UNVERIFIED | Precisão do GC é fase 18/46 |
| P27.3.u1 | Itable por (tipo, interface); dedupe por conteúdo | banner/§12 | OK | `tests/interfaces/itable_dedup.tn(+.expected)` | §12 ainda lista dedup como aberta (STALE) |
| P27.4.u1 | `object_safe/build_itable/coerce_to_interface` | §4 | STALE | sem símbolos | funcionalidade existe com outros nomes |
| P27.2.u1 | Fora de escopo: downcast / cast entre interfaces | §2 | DEVIATES | `tests/classes/is_check.tn`: `is` p/ classe e interface em runtime (fase 52) | |

## 2. Diagnósticos

| Código | Spec | Emitido em | Teste | Veredicto |
|---|---|---|---|---|
| E2506 | §7 | `check.rs:2171` | `interfaces/not_object_safe.tn`, `not_object_safe_generic.tn`, `layers/hash_not_object_safe.tn` | OK |
| E0301 | §7 | `check.rs` (mismatch; escape L13909) | `interfaces/interface_value_non_implementer.tn`, `interface_value_struct_return.tn` | OK |
| E2508 | §7 "missing interface method while building an itable" | `codegen-c/src/types.rs:241`, `codegen-llvm/src/types.rs:287` **e** `mir_ownership.rs:243,300` ("use of a partially moved aggregate", fase 28) | `tests/move/partial_field_use_aggregate.tn` (sentido da 28) | DEVIATES: **mesmo código, dois significados** |
| E2001 | §7 | `report.rs:39` | `tests/storage/strict_*` | OK |
| P1900 | citado §5.4 | `report.rs:49` | nenhum `.tn` | UNTESTED |
| E2507 | §7 nota ("owned by Phase 28") | `mir_ownership.rs:273,457` | `tests/move/partial_field_use_moved.tn` | OK (outra fase) |

## 3. Verificação do banner

| Afirmação | Veredicto | Evidência |
|---|---|---|
| rev 7: implements transitivo; itable por interface do fecho | verdadeira (código) | `interface_closure` nos dois backends |
| "A sub-interface value is still not upcast" | verdadeira (operando interface intocado) | `lower.rs:coerce` |
| rev 6: sem E1101 no `for` | verdadeira | `forbody_dynamic_dispatch.tn` |
| rev 5: classificação `Heap+Traced` + P1900/E2001 | verdadeira | `report.rs` |
| rev 4: coerção em `FnBuilder::coerce`; call args/per-element inalterados sem double-wrap | verdadeira | `lower.rs:709` |
| rev 4: struct `data` retornado ⇒ E0301 salvo classe | verdadeira p/ formas listadas | `check.rs:13900` |
| "content-based itable dedup" | verdadeira | `itable_dedup.tn` |
| "Heap + Owned/Region and deeper struct-data escapes remain" | verdadeira | §1 |

## 4. Design ↔ spec
- `interfaces-inheritance-dispatch.md`: object safety conservadora; spec 27 §12 "Exact object-safety rule set" aberta, código já assume um conjunto (L3099-3145) — documentar.
- Conflito: E2508 duplo; E0301 usado como "não implementa" (§7) apesar do design preferir E2501-like.
- Abertas §12: dedup (resolvida), downcast (resolvida em 52), ABI pública (aberta, código usa `(16,8)`).

## 5. Qualidade da spec
| Item | Nota | Falta |
|---|---|---|
| modelo de dados | 1 | `Itable` sem layout; `InterfaceCtor` só em prosa |
| algoritmo | 1 | construção de itable e closure de supers não descrita |
| exemplo trabalhado | 0 | |
| erros | 1 | E2508 conflitante; E0301 com 3 significados |
| interfaces | 0 | nomes fictícios |
| aceite | 1 | "traced safely" sem critério mensurável |

## 6. Gaps candidatos
| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| Interface value sobre `struct` (data = endereço de frame) que escapa por agregado/parâmetro/closure/chamada é aceito sem diagnóstico | impl-defect (DEFERRED sem trava) | P27.5.5.3 | alta | ty/check + hir/escape |
| E2508 com dois significados (itable vs aggregate parcialmente movido) | spec-defect | §7 | média | spec 27/28 |
| Object safety mais estrita que a spec (receptor sem acesso; interface em params) | spec-defect | P27.5.2.1 | baixa | spec |
| Rev 7 sem fixture dedicada; sem negativo de upcast de sub-interface | test-missing | P27.5.6.3-4 | média | tests/interfaces |
| P1900 sem teste | test-missing | P27.5.4.2 | baixa | tests/storage |
| §2 lista Owned/Region como in-scope | spec-defect | P27.5.4.4 | baixa | spec |
| Coercao de argumento write para interface consome implementador com Drop; campo projetado usa endereco do slot indireto em vez do objeto (A27-07, corrigido 2026-11-26) | impl-defect | P27.5.6 / Phase41 access intents | alta | mir/lower + codegen-llvm |

## 7. Dados de conversão v2
- Mover para `docs/status/phase-27.md`: banner L3-33, §5.4 "rev 5 (implemented)" (estado), §12 itens 5-6 (estado), notas de fix round de §5.5.
- Mapa: object-safety → `ty::check::Checker::interface_object_safe`; coerção → `mir::lower::FnBuilder::coerce` + `HirExpr::InterfaceCtor` (HIR) / `Rvalue::InterfaceCtor`; itables → `codegen-c/src/types.rs` (L100-250) / `codegen-llvm/src/types.rs` (L109-290), `ty::interface_closure`; storage → `analyses::report::emit_storage_policy`.
- Criar: regra de escape de `data` para struct (análise por provenance), código único p/ itable ausente.
- Exemplo: `tests/interfaces/interface_value_single.tn` (+`.expected`) para fonte→MIR(`InterfaceCtor`)→C/LLVM.
- Incógnita: custo de estender o escape tracker de `hir/escape.rs` p/ parâmetros interface (spike).
