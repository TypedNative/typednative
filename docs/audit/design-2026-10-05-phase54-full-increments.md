# Auditoria de design — docs/superpowers/plans/2026-10-05-phase54-full-increments.md

Documento: plano ad hoc de implementação (341 linhas), `Plan status: Partial`; "Spec: ... (Revision 2) — normative". Não é design nem spec: é quadro de tarefas (54.1–54.16). Relatório da fase: `docs/audit/phase-54.md`. Contagem de rótulos: 79 passos `[Done]`; 8 `[Partial]`/`[Blocked]`.

## Verificação do quadro "Status" contra o código

| Tarefa | Status declarado | Verificado | Veredicto da afirmação |
|---|---|---|---|
| 54.1–54.3 I1 core | Done | `ty/src/const_generic.rs`, unit tests de identidade; `fixed_array_const_instances.tn` | verdadeira |
| 54.4 const eval/validação | Partial (meta producer; E5401 reservado) | E5402–E5407 em `check.rs`; E5402 só negativos (phase-54 G5) | verdadeira, mas o "Done" parcial omite G5 (const tipado ≠ usize aceito) |
| 54.5 propriedades | Done | unit `a_fixed_array_derives_size_and_align_from_its_element`, `array_*` | verdadeira |
| 54.6 construção/literais | Done | `fixed_array_literal.tn`, `an_array_literal_with_the_wrong_count_is_e5404` | **falsa/incompleta**: forma `[v; N]` (spec §2.6.3) não existe (`parser/src/expr.rs:503` só lista); o plano não tem tarefa para ela |
| 54.7 index/slice/len | Done | `fixed_array_slice.tn`, `fixed_array_len.tn`, `a_constant_index_outside_the_fixed_length_is_e0301` | parcialmente verdadeira: E0301 só para índice literal e N concreto; sem checagem pós-substituição |
| 54.8 ownership/move/drop | Partial | `fixed_array_drop*.tn`, `element_move_*.tn` | verdadeira |
| 54.9 GC | Done | `fixed_array_gc.tn` (`TN_GC_THRESHOLD=1`) | verdadeira |
| 54.10 AlignedPtr | Done | check.rs:2696 + 3 unit tests | verdadeira (sem `.tn`) |
| 54.11/54.12 backends | Done | `fixed_array_abi/field/nested/of_structs.tn` + `.expected` | verdadeira; **overflow de layout** (`layout.rs:array_size_align`, `saturating_mul(n as u32)`) não coberto |
| 54.13 meta | Partial | `const_generic_when.tn`, `const_size_*.tn` | verdadeira |
| 54.14 Phase 48 I3 | Done | `const_generic_extend.tn`, `const_generic_predicate.tn` | verdadeira |
| 54.15 Phase 50/S2 | Blocked | `Array<T>` lib distinta | verdadeira |
| 54.16 regressão | Done ("directive 960/960; codegen 451/451") | não executado (regra 2); linha de base atual 966/0 | não verificável aqui; números de suíte defasados (960 vs 966) |

## Divergências plano × spec/código

1. Cabeçalho cita spec **Revision 2**; spec atual rev 5 (E5408, `[T;N]` sugar rev 4). Plano usa "`[T; N]` ≡ `Array<T, N>` ... do not land it in this phase's code without that spec change" — spec rev 4 já aprovou a mudança de spec mas a implementação `Array<T,N>` continua inexistente: o plano não tem tarefa que a entregue (phase-54 G2).
2. Plano exige "Tests: every semantic rule gets ... a compile-fail fixture" (Global Constraints) — **não cumprido**: só E5408 tem `.tn` compile-fail em `tests/arrays` (E5402–E5407, E5404, E5405, E0301 só unit).
3. "Review Focus 5: const arg não compile-time ou não `usize` — rejected, never fabricated": E5407 ok; "não usize" só para negativos.
4. `[Partial]` 54.8 Step 2: "runtime-indexed element move" registrado como deferral explícito — consistente com E5408.

## Dados úteis para v2

- O quadro "Status" é o mais próximo de `docs/status/phase-54.md` e deve ser movido para lá; as listas "Review Focus" e "Global Constraints" mapeiam para §1/§2 do v2 e para a "Conformidade".
- Tarefas ausentes do plano: `[v; N]`, aceitar a grafia `Array<T,N>`, checagem de índice constante pós-substituição, overflow de layout.
