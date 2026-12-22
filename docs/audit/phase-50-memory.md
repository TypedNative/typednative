# Auditoria — Phase 50, área C: fundações de memória (§4: core.mem, Ptr/NonNull, Deref/DerefWrite/AsPtr/Drop)

Spec: §4.1–§4.5 (linhas 373–488), §9.5#2,#7,#8; §8.4 P50-I3-R1/R2, P50-06-R1.
Código: `crates/resolve/src/stdlib.rs` `CORE_MEM` (l.796), `CORE_PTR` (l.811, placeholder), `CORE_OPS` (l.816); `crates/ty/src/check.rs` (E2403 l.4429/4464/4562, E4201 l.8656, E4004 l.10762–10851, E5006 l.1031); `crates/resolve/src/prelude.rs:DESTRUCTOR_PROTOCOL`.
Testes: `tests/layers/{core_mem_swap_replace,core_mem_swap_fixed_address,core_ops*,ptr_*,nonnull_subtype,alloc_unique_ptr}.tn`, `tests/trusted/{nonnull_*,ptr_cast_*,ptr_requires_trusted,raw_*}.tn` (~45 arquivos).
Sondas: m1/m1b/m2/m3/m4 (mem/ops), n1 (raw_copy de tipo com Drop).

## 1. Inventário

| ID | Regra | Fonte | Veredicto | Evidência | Nota |
|---|---|---|---|---|---|
| P50.4.1.1 | `core.mem` exporta `size_of`, `align_of`, `swap`, `replace` (importável, não prelude) | §4.1, §2.5 | DEVIATES | sonda m1: `size_of<i64>()`/`align_of<i32>()` aceitos **sem import** (builtins globais); `core.mem.size_of<i64>()` → E0201/E0202; `swap` sem import → E0201 (ok); com `import core.mem;` `mem.swap(a,b)` e `size_of<i64>()` funcionam (m1b → `82`) | `CORE_MEM` só declara `swap`/`replace`; `size_of`/`align_of` são intrínsecos globais, forma qualificada `core.mem.size_of` não existe |
| P50.4.1.2 | `swap<T>(write a, write b) where T.Movable`; `replace<T>(write dest, move value): T` | §4.1 | OK | `CORE_MEM`; `tests/layers/core_mem_swap_replace.tn` | |
| P50.4.1.3 | `T` `@fixed_address` rejeitado: E4201 | §4.1 | OK | sonda m2 (E4201); `tests/layers/core_mem_swap_fixed_address.tn` | |
| P50.4.1.4 | Helpers sensíveis (`forget`, `raw_copy`, `raw_move`, acesso não-inicializado) integram com `trusted` | §4.1 | PARTIAL | `forget`/`mem.forget` **não existe** (sonda m3 E0201); `raw_copy` existe como `T.raw_copy` (Phase 40, `tests/trusted/raw_ops.tn`); `raw_move` não verificado | a spec cita-os como existentes; só `raw_copy` está em `trusted/` |
| P50.4.1.5 | `raw_copy` de dono não neutralizado = double-ownership **E3702** | §4.1, §7, §9.2 | DEVIATES (código) | sonda n1: rejeitado, mas com **E4005** ("raw_copy would bypass the drop responsibility"); `rg E3702 crates` vazio | E3702 declarado na Phase 37 (`phase-37…md:197`) e nunca emitido. Spec cita código errado/inexistente |
| P50.4.2.1 | `Ptr<T>`/`NonNull<T>` ficam em `core.ptr`, importáveis, não prelude | §4.2/§2.5 | DEVIATES | `CORE_PTR` = comentário; sonda b2 da área A: nomeáveis sem import | divergência registrada em `prelude.rs` |
| P50.4.2.2 | `Ptr`: `is_null`, `cast<U>`, `address`, comparação ordinária | §4.2 | OK | `tests/trusted/ptr_cast_ordinary.tn`, `ptr_cast_field_path.tn`, `ptr.tn` | |
| P50.4.2.3 | `cast<U>` não cria non-null: `NonNull.cast` preserva | §4.2 | OK | `tests/trusted/ptr_cast_no_nonnull.tn`, `ptr_cast_not_pointer.tn`, `ptr_cast_arity.tn` | |
| P50.4.2.4 | Raw read/write/unchecked → `trusted` (E4001/E4002) | §4.2/§4.4 | OK | `tests/trusted/{ptr,raw,unchecked}_requires_trusted.tn` | |
| P50.4.3.1 | `Deref<T>`/`DerefWrite<T>`/`AsPtr<T>`/`Drop` em `core.ops` com acessos `read`/`write` | §4.3 | OK | `CORE_OPS`; `tests/layers/core_ops.tn`; sonda m4 | comentário `SPEC-GAP` em `stdlib.rs:814` (retorno `read T` "sem spelling") está **STALE**: o corpo usa `: read T` e a spec §4.3 diz landed (Phase 41 rev 8) |
| P50.4.3.2 | Unicidade do alvo: 2º `Deref<U>` = E2403 (direto/herdado/diamond/classe) | §4.3, §9.5#7 | OK | `check.rs:4429-4562`; `tests/layers/core_ops_{duplicate,inherited_target,diamond,class_*}.tn`; sonda m4 | sonda m4 duas impls: além de E2403, emite **E2505 apontando para `<stdlib:core.ops>:2:5`** (span em fonte da stdlib, não do usuário): qualidade de diagnóstico |
| P50.4.3.3 | `Drop` reconhecido pelo módulo `core.ops`, não pelo nome; implica `NeedsDrop` e não `Copyable` | §4.3 | OK | `prelude.rs:DESTRUCTOR_PROTOCOL`; `core_ops_drop.tn`, `core_ops_drop_moved.tn`; `alloc_unique_ptr.tn` | |
| P50.4.3.4 | Sem operador de deref; `Deref` não torna `Ptr` seguro (§9.5#8) | §4.3 | UNTESTED | nenhum teste `.tn` afirma "deref() de Ptr fora de trusted ainda E4001" | |
| P50.4.4.1 | Construção `NonNull` estaticamente nula rejeitada antes do codegen: E4004 | §4.4 | OK | `check.rs:10762-10851`; `tests/trusted/nonnull_{null,constant_zero,from_null_ptr,local_*}.tn` | |
| P50.4.4.2 | Invariante runtime exige `trusted` explícito | §4.4 | OK | `tests/trusted/nonnull_assume_aligned_zero.tn`, `from_raw_parts.tn` | |
| P50.4.5.1 | Smart pointer não subtipa/herda `Ptr`/`NonNull` (E5006) | §4.5 | OK | `check.rs:1031`; 4 `.tn` (área A) | sem teste para `Rc`/`Arc` — só tipos de usuário |
| P50.4.5.2 | `UniquePtr`/`Rc`/`Arc` expõem endereço bruto só via `AsPtr` | §4.5 | UNVERIFIED | `alloc_unique_ptr.tn` usa `as_ptr`? não confirmei para `Rc`/`Arc` (ver área D) | |

## 2. Diagnósticos

| Código | Spec | Emitido | Teste | Veredicto |
|---|---|---|---|---|
| E2403 | §4.3 | `check.rs:4429/4464/4562` | 6 `.tn` | OK |
| E4004 | §4.4 (rev) | `check.rs:10762+` | 7 `.tn` | OK (código fora da tabela §7; vem de Phase 40) |
| E4201 | §4.1 | `check.rs:8656` | `core_mem_swap_fixed_address.tn` | OK |
| E4001/E4002 | §4.2/§9.2 | Phase 40 | `tests/trusted/*requires_trusted.tn` | OK |
| E3702 | §4.1, §9.2, §7 | **nunca** | nenhum | MISSING (substituído por E4005 na prática) |
| E4005 | — (não citado na §7) | `check.rs` (raw_copy) | `tests/trusted/raw_overlap.tn`? (não afirma E4005) | órfão |
| E5006 | §4.5 | `check.rs:1035` | 4 `.tn` | OK |

## 3. Banner (I3)

| Afirmação | Veredicto | Evidência |
|---|---|---|
| "I3 Done — Remaining: none" (§10.2) | verdadeira nos itens do ledger; **mas** `forget`/`raw_move` (§4.1) e `core.mem.size_of` qualificado não existem | sonda m1/m3 |
| "swap/replace landed rev 19; where T.Movable rejects @fixed_address (E4201)" | verdadeira | m2 |
| "cast<U> binding and field-path receivers (rev 59)" | verdadeira | `ptr_cast_field_path.tn` |
| "target uniqueness E2403 across direct/inherited/diamond/class-base" | verdadeira | 6 `.tn` |
| "return-access spelling landed at Phase 41 rev 8" | verdadeira | `CORE_OPS` usa `: read T` |

## 4. Design ↔ spec
- Design §10 inclui `forget`/`raw_move`/`raw_copy` como helpers de `core.mem`; spec §4.1 os cita de forma condicional ("must integrate"); código: só `T.raw_copy` (Phase 40). Lacuna spec/impl.
- Design §13 prefere associated type `Target` (P50-06-R1, aberto, spelling) — consistente.

## 5. Qualidade da spec

| Item | Nota | Falta |
|---|---|---|
| Modelo de dados | 1 | semântica de `NonNull` sem layout/ABI |
| Algoritmo | 2 | — |
| Exemplo trabalhado | 1 | nenhum atravessando `Deref` → MIR |
| Tabela de erros | 1 | cita E3702 (inexistente), omite E4005/E4004 na tabela §7 |
| Interfaces | 1 | quem despacha `Deref`: "Phase 24 static UFCS" sem contrato |
| Critérios | 2 | |

## 6. Gaps

| Gap | Classe | Regra | Sev. | Dono |
|---|---|---|---|---|
| G-C1 `core.mem` não exporta `size_of`/`align_of` (globais), nem `forget`/`raw_move`; spec lista-os | spec-defect / impl-defect | P50.4.1.1/4 | média | resolve/stdlib, Phase 40 |
| G-C2 E3702 citado e nunca emitido; raw_copy-de-dono é E4005 | spec-defect | P50.4.1.5 | baixa | spec/Phase 37 |
| G-C3 comentário SPEC-GAP obsoleto em `CORE_OPS` | stale | P50.4.3.1 | baixa | stdlib |
| G-C4 E2505 com span na stdlib quando há 2 impls de `Deref<T>` | impl-defect (diag) | P50.4.3.2 | baixa | ty |
| G-C5 sem teste p/ "Deref nao contorna trusted" (§9.5#8) | test-missing | P50.4.3.4 | baixa | `tests/trusted/deref_does_not_bypass_trusted_e4001.tn` (compile-fail, **E4001**): um `Deref<i32>` cujo corpo faz `self.p.raw_read()` continua precisando de fronteira `trusted`; fechado 2026-11-01 |

## 7. Dados v2
- Status → `docs/status/phase-50.md`: blocos "**Landed (rev 18)**" (§4.2) e a lista "(rev 23, P50-07-R4)" em §4.3.
- Mapa: `swap`/`replace` → `CORE_MEM` (corpo em TN com `let move`); `Deref` dispatch → `ty::check` (interface method by receiver access); `Drop` → `resolve::prelude::DESTRUCTOR_PROTOCOL` + `ty::type_copyable_of`.
- Não auditado: lowering MIR/C/LLVM de `deref_write` com trampolines `write self` (banner rev I3); `raw_move`.
